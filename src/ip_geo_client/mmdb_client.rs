use std::{env, net::IpAddr, sync::Arc};

use crate::{configs_parser::Config, ip_geo_checker::GeoIpResponse};

use super::{GetGeoIpInfo, IpGeoProviderType, NewProvider};

#[derive(Clone)]
pub struct MMDBClient {
    reader: Arc<maxminddb::Reader<Vec<u8>>>,
}

impl NewProvider for MMDBClient {
    fn new(config: &Config) -> Self {
        let mmdb_path = config.mmdb_path.clone().unwrap_or_else(|| {
            env::var("MMDB_PATH").unwrap_or_else(|_| "./mmdb/GeoLite2-City.mmdb".to_string())
        });
        let reader = maxminddb::Reader::open_readfile(&mmdb_path)
            .expect("Failed to open MMDB database file");
        Self {
            reader: Arc::new(reader),
        }
    }

    fn get_provider_type(&self) -> String {
        IpGeoProviderType::MMDB.to_string()
    }
}

fn city_to_geoip_response(ip: IpAddr, record: Option<maxminddb::geoip2::City<'_>>) -> GeoIpResponse {
    let Some(record) = record else {
        return GeoIpResponse {
            query: ip.to_string(),
            ..Default::default()
        };
    };

    let country_code = record.country.iso_code.unwrap_or_default().to_string();
    let region = record
        .subdivisions
        .first()
        .and_then(|sub| sub.iso_code)
        .unwrap_or_default()
        .to_string();
    let city = record
        .city
        .names
        .english
        .unwrap_or_default()
        .to_string();

    GeoIpResponse {
        query: ip.to_string(),
        country: country_code.clone(),
        country_code,
        region,
        region_name: String::new(),
        city,
        lat: record.location.latitude.unwrap_or_default(),
        lon: record.location.longitude.unwrap_or_default(),
    }
}

impl GetGeoIpInfo for MMDBClient {
    #[allow(refining_impl_trait)]
    async fn get_geoip_info(&self, ip: IpAddr) -> Result<GeoIpResponse, maxminddb::MaxMindDbError> {
        let record: Option<maxminddb::geoip2::City<'_>> = self.reader.lookup(ip)?.decode()?;
        Ok(city_to_geoip_response(ip, record))
    }

    #[allow(refining_impl_trait)]
    async fn batch_get_ip_info(
        &self,
        ips: &[IpAddr],
    ) -> Result<Vec<GeoIpResponse>, maxminddb::MaxMindDbError> {
        let mut results = Vec::with_capacity(ips.len());
        for &ip in ips {
            let record: Option<maxminddb::geoip2::City<'_>> = self.reader.lookup(ip)?.decode()?;
            results.push(city_to_geoip_response(ip, record));
        }
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn test_city_to_geoip_response_none() {
        let ip = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
        let res = city_to_geoip_response(ip, None);
        assert_eq!(res.query, "192.0.2.1");
        assert_eq!(res.country_code, "");
        assert_eq!(res.city, "");
    }

    #[test]
    fn test_city_to_geoip_response_partial_fields() {
        let ip = IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8));
        let mut city = maxminddb::geoip2::City::default();
        city.country.iso_code = Some("US");
        let res = city_to_geoip_response(ip, Some(city));
        assert_eq!(res.query, "8.8.8.8");
        assert_eq!(res.country_code, "US");
        assert_eq!(res.region, "");
        assert_eq!(res.city, "");
        assert_eq!(res.lat, 0.0);
        assert_eq!(res.lon, 0.0);
    }
}
