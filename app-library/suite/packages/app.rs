use exact_app::Error;
use exact_packages::device;

#[derive(Default)]
struct PackagesApp;

exact_app::export!(PackagesApp: probePackages, probeRefusal);

impl PackagesApp {
    async fn probe_packages(&self) -> Result<String, Error> {
        let (info, net) = exact_app::join!(device::get_info(), device::get_network());
        let info = info?;
        let net = net?;
        Ok(format!(
            "{}:{}:{}:{}",
            info.os,
            info.logical_cpus as i64,
            net.connection.as_str(),
            net.revision as i64
        ))
    }

    async fn probe_refusal(&self) -> Result<String, Error> {
        match device::get_network().await {
            Ok(_) => Ok("unexpected-ok".into()),
            Err(err) => Ok(format!("refused:{}", err.code)),
        }
    }
}
