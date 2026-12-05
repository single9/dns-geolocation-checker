#![allow(dead_code)]

use serde::Deserialize;
use std::net::{IpAddr, Ipv4Addr};

use crate::configs_parser::{Config, DomainConfig};
use crate::dns_client::DnsResolver;
use crate::ip_geo_client::{GetGeoIpInfo, IpGeoClient, IpGeoProvider};

#[cfg(feature = "ip-api")]
use crate::ip_geo_client::ip_api_client::IpApiClient;
#[cfg(feature = "mmdb")]
use crate::ip_geo_client::mmdb_client::MMDBClient;

/// A struct to hold the response for the Geo IP API
#[derive(Default, Debug, Clone, Deserialize)]
pub struct GeoIpResponse {
    pub query: String,
    pub country: String,
    #[serde(rename = "countryCode")]
    pub country_code: String,
    pub region: String,
    #[serde(rename = "regionName")]
    pub region_name: String,
    pub city: String,
    pub lat: f64,
    pub lon: f64,
}

/// A struct to hold the tested data
#[derive(Debug, Clone)]
pub struct IpGeoCheckerTestedData {
    /// The host of the domain
    pub host: String,
    /// The IP address
    pub ip: IpAddr,
    /// The response from the ip-api.com API
    pub geoip: GeoIpResponse,
    /// The subnet
    pub subnet: String,
    /// The expected country code
    pub expected: String,
    /// The actual country code
    pub actual: String,
    /// The error message
    pub error: Option<String>,
}

impl Default for IpGeoCheckerTestedData {
    fn default() -> Self {
        Self {
            host: "".to_string(),
            ip: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            geoip: GeoIpResponse::default(),
            subnet: "".to_string(),
            expected: "".to_string(),
            actual: "".to_string(),
            error: None,
        }
    }
}

impl IpGeoCheckerTestedData {
    pub fn set_host(&mut self, host: &str) -> &mut Self {
        self.host = host.to_string();
        self
    }

    pub fn set_ip(&mut self, ip: IpAddr) -> &mut Self {
        self.ip = ip;
        self
    }

    pub fn set_geoip(&mut self, geoip: GeoIpResponse) -> &mut Self {
        self.geoip = geoip;
        self
    }

    pub fn set_subnet<T: ToString>(&mut self, subnet: T) -> &mut Self {
        self.subnet = subnet.to_string();
        self
    }

    pub fn set_expected(&mut self, expected: &str) -> &mut Self {
        self.expected = expected.to_string().to_ascii_lowercase();
        self
    }

    pub fn set_actual(&mut self, actual: &str) -> &mut Self {
        self.actual = actual.to_string().to_ascii_lowercase();
        self
    }

    /// Check if the expected country code matches the actual country code
    pub fn test(&self) -> Self {
        if self.expected == self.actual {
            self.clone()
        } else {
            let mut err_res = self.clone();
            err_res.error = Some(format!(
                "Expected: {}, Actual: {}",
                self.expected, self.actual
            ));
            err_res.clone()
        }
    }

    pub fn is_err(&self) -> bool {
        self.error.is_some()
    }

    pub fn is_ok(&self) -> bool {
        self.error.is_none()
    }

    pub fn err(&self) -> Option<String> {
        self.error.clone()
    }
}

#[derive(Default, Clone, Debug)]
pub struct IpGeoCheckerResult {
    pub domain: DomainConfig,
    pub geoip: Vec<GeoIpResponse>,
    pub expected: String,
    pub actual: bool,
}

#[derive(Clone, Debug)]
pub struct IpGeoCheckerBuilder {
    dns_resolver: DnsResolver,
    config: Config,
}

impl Default for IpGeoCheckerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl IpGeoCheckerBuilder {
    pub fn new() -> Self {
        Self {
            dns_resolver: DnsResolver::Google,
            config: Config::default(),
        }
    }

    pub fn config(&mut self, config: &Config) -> &mut Self {
        self.config = config.clone();
        self
    }

    pub fn dns_resolver(&mut self, dns_resolver: DnsResolver) -> &mut Self {
        self.dns_resolver = dns_resolver;
        self
    }

    #[cfg(feature = "ip-api")]
    pub fn with_ip_api_client(&mut self) -> anyhow::Result<IpGeoChecker<IpApiClient>> {
        Ok(IpGeoChecker {
            client: IpGeoClient::with_provider::<IpApiClient>(&self.config)?,
            dns_resolver: self.dns_resolver.clone(),
            config: self.config.clone(),
        })
    }

    #[cfg(feature = "mmdb")]
    pub fn with_mmdb_client(&mut self) -> anyhow::Result<IpGeoChecker<MMDBClient>> {
        Ok(IpGeoChecker {
            client: IpGeoClient::with_provider::<MMDBClient>(&self.config)?,
            dns_resolver: self.dns_resolver.clone(),
            config: self.config.clone(),
        })
    }
}

#[derive(Clone)]
pub struct IpGeoChecker<T> {
    client: IpGeoProvider<T>,
    dns_resolver: DnsResolver,
    config: Config,
}

impl<T: GetGeoIpInfo + Clone> IpGeoChecker<T> {
    /// Create a new instance of the IpGeoChecker
    #[allow(clippy::new_ret_no_self)]
    pub fn new() -> IpGeoCheckerBuilder {
        IpGeoCheckerBuilder::new()
    }

    /// Check the Geo IP of the domains
    pub async fn check(&self) -> Vec<IpGeoCheckerTestedData> {
        let resolver = self.dns_resolver.connect().await;
        let test_subnets = &self.config.test_subnets;

        let mut tasks = vec![];
        let mut immediate_errors = vec![];

        for domain in &self.config.domain {
            for geo in &domain.geo_routing {
                let Some(country_cfg) = test_subnets.get(geo) else {
                    let mut err_data = IpGeoCheckerTestedData::default();
                    err_data.set_host(&domain.host).set_expected(geo);
                    err_data.error = Some(format!(
                        "Missing test_subnets configuration for country '{geo}'"
                    ));
                    immediate_errors.push(err_data);
                    continue;
                };

                for subnet in &country_cfg.subnets {
                    let host = domain.host.clone();
                    let c_geo = geo.clone();
                    let c_resolver = resolver.clone();
                    let c_subnet = subnet.clone();

                    tasks.push(async move {
                        let ips = match c_resolver.resolve_with_subnet(&host, &c_subnet).await {
                            Ok(ips) => ips,
                            Err(err) => {
                                let mut err_data = IpGeoCheckerTestedData::default();
                                err_data
                                    .set_host(&host)
                                    .set_subnet(&c_subnet)
                                    .set_expected(&c_geo);
                                err_data.error = Some(format!("DNS resolution failed: {err}"));
                                return vec![err_data];
                            }
                        };

                        let geoip_list = match self.client.batch_get_ip_info(&ips).await {
                            Ok(list) => list,
                            Err(err) => {
                                let mut err_data = IpGeoCheckerTestedData::default();
                                err_data
                                    .set_host(&host)
                                    .set_subnet(&c_subnet)
                                    .set_expected(&c_geo);
                                err_data.error = Some(format!("GeoIP lookup failed: {err}"));
                                return vec![err_data];
                            }
                        };

                        geoip_list
                            .into_iter()
                            .map(|ip_info| {
                                let mut tested = IpGeoCheckerTestedData::default();
                                tested
                                    .set_host(&host)
                                    .set_geoip(ip_info.clone())
                                    .set_subnet(&c_subnet)
                                    .set_expected(&c_geo)
                                    .set_actual(&ip_info.country_code);

                                match ip_info.query.parse::<IpAddr>() {
                                    Ok(parsed_ip) => {
                                        tested.set_ip(parsed_ip);
                                        tested.test()
                                    }
                                    Err(err) => {
                                        tested.error = Some(format!(
                                            "Invalid IP '{}' in GeoIP response: {err}",
                                            ip_info.query
                                        ));
                                        tested
                                    }
                                }
                            })
                            .collect::<Vec<IpGeoCheckerTestedData>>()
                    });
                }
            }
        }

        let mut results: Vec<IpGeoCheckerTestedData> = futures::future::join_all(tasks)
            .await
            .into_iter()
            .flatten()
            .collect();
        results.extend(immediate_errors);
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    #[test]
    fn test_ip_geo_checker_tested_data_set_host() {
        let mut data = IpGeoCheckerTestedData::default();
        data.set_host("example.com");
        assert_eq!(data.host, String::from("example.com"));
    }

    #[test]
    fn test_ip_geo_checker_tested_data_set_ip() {
        let mut data = IpGeoCheckerTestedData::default();
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        data.set_ip(ip);
        assert_eq!(data.ip, ip);
    }

    #[test]
    fn test_ip_geo_checker_tested_data_set_geoip() {
        let mut data = IpGeoCheckerTestedData::default();
        let geoip = GeoIpResponse::default();
        data.set_geoip(geoip.clone());
        assert!(data.geoip.query == geoip.query);
    }

    #[test]
    fn test_ip_geo_checker_tested_data_set_subnet() {
        let mut data = IpGeoCheckerTestedData::default();
        data.set_subnet("");
        assert_eq!(data.subnet, String::from(""));
    }

    #[test]
    fn test_ip_geo_checker_tested_data_set_expected() {
        let mut data = IpGeoCheckerTestedData::default();
        data.set_expected("US");
        assert_eq!(data.expected, String::from("us"));
    }

    #[test]
    fn test_ip_geo_checker_tested_data_set_actual() {
        let mut data = IpGeoCheckerTestedData::default();
        data.set_actual("US");
        assert_eq!(data.actual, String::from("us"));
    }

    #[test]
    fn test_ip_geo_checker_tested_data_test_success() {
        let mut data = IpGeoCheckerTestedData::default();
        data.set_expected("US").set_actual("US");
        assert!(data.test().is_ok());
    }

    #[test]
    fn test_ip_geo_checker_tested_data_test_failure() {
        let mut data = IpGeoCheckerTestedData::default();
        data.set_expected("US").set_actual("CA");
        assert!(data.test().is_err());
    }

    #[derive(Clone)]
    struct MockGeoProvider;

    impl GetGeoIpInfo for MockGeoProvider {
        #[allow(refining_impl_trait)]
        async fn get_geoip_info(&self, ip: IpAddr) -> Result<GeoIpResponse, std::io::Error> {
            Ok(GeoIpResponse {
                query: ip.to_string(),
                country_code: "US".to_string(),
                ..Default::default()
            })
        }

        #[allow(refining_impl_trait)]
        async fn batch_get_ip_info(
            &self,
            ips: &[IpAddr],
        ) -> Result<Vec<GeoIpResponse>, std::io::Error> {
            Ok(ips
                .iter()
                .map(|ip| GeoIpResponse {
                    query: ip.to_string(),
                    country_code: "US".to_string(),
                    ..Default::default()
                })
                .collect())
        }
    }

    #[tokio::test]
    async fn test_check_handles_missing_subnet_and_dns_error_without_panic() {
        let mut test_subnets = std::collections::HashMap::new();
        test_subnets.insert(
            "bad".to_string(),
            crate::configs_parser::RoutingCountryConfig {
                subnets: vec!["not_a_subnet".to_string()],
            },
        );
        let config = Config {
            test_subnets,
            domain: vec![DomainConfig {
                host: "example.com".to_string(),
                geo_routing: vec!["missing_country".to_string(), "bad".to_string()],
            }],
            ..Default::default()
        };

        let checker = IpGeoChecker {
            client: IpGeoProvider(MockGeoProvider),
            dns_resolver: DnsResolver::Google,
            config,
        };

        let results = checker.check().await;
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|r| r.is_err()));
    }
}
