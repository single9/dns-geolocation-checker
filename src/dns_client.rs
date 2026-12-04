#![allow(dead_code)]

use std::fmt::Debug;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use hickory_net::client::Client;
use hickory_net::runtime::TokioRuntimeProvider;
use hickory_net::udp::UdpClientStream;
use hickory_net::xfer::FirstAnswer;
use hickory_net::DnsHandle;
use hickory_proto::rr::{Name, RData};
use hickory_proto::{
    op::{Edns, Message, Query},
    rr::{rdata::opt::EdnsOption, DNSClass, RecordType},
};

/// The address of a DNS server
///
/// This can be either a predefined server or a custom one
#[derive(Clone, Debug)]
pub enum DnsServerAddr {
    /// Google's public DNS server
    Google,
    /// CloudFlare's public DNS server
    CloudFlare,
    /// Custom DNS server
    Custom(SocketAddr),
}

impl DnsServerAddr {
    /// Get the address of the DNS server
    pub fn addr(&self) -> SocketAddr {
        match *self {
            DnsServerAddr::Google => SocketAddr::from(([8, 8, 8, 8], 53)),
            DnsServerAddr::CloudFlare => SocketAddr::from(([1, 1, 1, 1], 53)),
            DnsServerAddr::Custom(addr) => addr,
        }
    }
}

#[derive(Clone)]
pub struct DnsClient {
    /// The DNS client
    client: Arc<Client<TokioRuntimeProvider>>,
}

impl DnsClient {
    /// Create a new DNS client
    pub async fn new(resolver: DnsServerAddr) -> Self {
        let addr = resolver.addr();
        let stream = UdpClientStream::builder(addr, TokioRuntimeProvider::default()).build();
        let (client, bg) = Client::from_sender(stream);

        tokio::spawn(bg);

        Self {
            client: Arc::new(client),
        }
    }

    /// Resolve a domain with a subnet
    pub async fn resolve_with_subnet(
        &self,
        domain: &str,
        subnet: &str,
    ) -> anyhow::Result<Vec<IpAddr>> {
        let name = Name::from_ascii(domain)?;
        let mut edns = Edns::new();
        edns.set_max_payload(1232).set_version(0);
        edns.options_mut()
            .insert(EdnsOption::Subnet(subnet.parse()?));

        let mut msg = Message::query();
        let mut query = Query::query(name, RecordType::A);
        query.set_query_class(DNSClass::IN);
        msg.metadata.recursion_desired = true;
        msg.add_query(query).set_edns(edns);

        let dns_res = self.client.send(msg.into()).first_answer().await?;
        let result = dns_res
            .answers
            .iter()
            .filter_map(|record| match &record.data {
                RData::A(address) => Some(IpAddr::from(address.0)),
                _ => None,
            })
            .collect::<Vec<IpAddr>>();

        Ok(result)
    }
}

impl Debug for DnsClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DnsClient")
    }
}

/// A DNS resolver
#[derive(Clone, Debug)]
pub enum DnsResolver {
    Google,
    CloudFlare,
    Custom(SocketAddr),
}

impl DnsResolver {
    /// Connect to the DNS server
    pub async fn connect(&self) -> DnsClient {
        match self {
            DnsResolver::Google => DnsClient::new(DnsServerAddr::Google).await,
            DnsResolver::CloudFlare => DnsClient::new(DnsServerAddr::CloudFlare).await,
            DnsResolver::Custom(addr) => DnsClient::new(DnsServerAddr::Custom(*addr)).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddrV4, ToSocketAddrs};

    #[tokio::test]
    async fn test_dns_server_addr_google() {
        let google = DnsServerAddr::Google.addr();
        assert_eq!(
            google,
            ("8.8.8.8", 53).to_socket_addrs().unwrap().next().unwrap()
        );
    }

    #[tokio::test]
    async fn test_dns_server_addr_cloudflare() {
        let cloudflare = DnsServerAddr::CloudFlare.addr();
        assert_eq!(
            cloudflare,
            ("1.1.1.1", 53).to_socket_addrs().unwrap().next().unwrap()
        );
    }

    #[tokio::test]
    async fn test_dns_server_addr_custom() {
        let custom_addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 1), 8080));
        let custom = DnsServerAddr::Custom(custom_addr).addr();
        assert_eq!(custom, custom_addr);
    }

    #[tokio::test]
    async fn test_resolve_with_subnet_valid() {
        let resolver = DnsResolver::Google;
        let client = resolver.connect().await;
        let result = client
            .resolve_with_subnet("example.com", "24.24.24.24/24")
            .await;
        assert!(result.is_ok());
        assert!(!result.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_resolve_with_subnet_invalid_subnet() {
        let resolver = DnsResolver::Google;
        let client = resolver.connect().await;
        let result = client
            .resolve_with_subnet("example.com", "not_a_subnet")
            .await;
        assert!(result.is_err());
    }
}
