use std::{net::IpAddr, sync::Arc, time::Duration};

use crate::{configs_parser::Config, ip_geo_checker::GeoIpResponse};

use super::{GetGeoIpInfo, IpGeoProviderType, NewProvider};

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct IpApiClient {
    api_base: String,
    client: Arc<reqwest::Client>,
}

impl NewProvider for IpApiClient {
    fn new(_: &Config) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
            .timeout(DEFAULT_REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            api_base: "http://ip-api.com".to_string(),
            client: Arc::new(client),
        }
    }

    fn get_provider_type(&self) -> String {
        IpGeoProviderType::IpApi.to_string()
    }
}

impl GetGeoIpInfo for IpApiClient {
    #[allow(refining_impl_trait)]
    async fn get_geoip_info(&self, ip: IpAddr) -> Result<GeoIpResponse, reqwest::Error> {
        let url = format!("{}/json/{}", self.api_base, ip);
        self.client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json::<GeoIpResponse>()
            .await
    }

    #[allow(refining_impl_trait)]
    async fn batch_get_ip_info(
        &self,
        ips: &[IpAddr],
    ) -> Result<Vec<GeoIpResponse>, reqwest::Error> {
        if ips.is_empty() {
            return Ok(vec![]);
        }

        let ips = ips.iter().map(|a| a.to_string()).collect::<Vec<String>>();
        let url = format!("{}/batch", self.api_base);
        self.client
            .post(url)
            .json(&ips)
            .send()
            .await?
            .error_for_status()?
            .json::<Vec<GeoIpResponse>>()
            .await
    }
}
