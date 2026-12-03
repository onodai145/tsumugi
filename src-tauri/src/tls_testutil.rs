//! TLS のテスト用の補助(Issue #540)。使い捨ての CA と、その CA が署名したサーバー証明書を作る。

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};

pub(crate) struct TestPki {
    /// CA 証明書(PEM)。`DbTls::ca_pem` に渡す。
    pub ca_pem: String,
    pub server_cert_pem: String,
    pub server_key_pem: String,
}

fn ca(name: &str) -> (CertificateParams, KeyPair) {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    (params, KeyPair::generate().unwrap())
}

impl TestPki {
    /// `sans` は、サーバー証明書の SAN(DNS 名か IP アドレスの文字列)。
    pub(crate) fn new(sans: &[&str]) -> Self {
        let (ca_params, ca_key) = ca("tsumugi-test-ca");
        let ca_cert = ca_params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(ca_params, ca_key);

        let server_key = KeyPair::generate().unwrap();
        let server_params =
            CertificateParams::new(sans.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        let server_cert = server_params.signed_by(&server_key, &issuer).unwrap();

        Self {
            ca_pem: ca_cert.pem(),
            server_cert_pem: server_cert.pem(),
            server_key_pem: server_key.serialize_pem(),
        }
    }

    /// 上の CA とは無関係な、別の CA 証明書(PEM)。「別の CA を信頼してもサーバー証明書は通らない」の確認に使う。
    pub(crate) fn unrelated_ca_pem() -> String {
        let (params, key) = ca("tsumugi-unrelated-ca");
        params.self_signed(&key).unwrap().pem()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_pem_for_ca_and_server() {
        let pki = TestPki::new(&["127.0.0.1", "localhost"]);
        assert!(pki.ca_pem.starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(pki
            .server_cert_pem
            .starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(pki.server_key_pem.contains("PRIVATE KEY"));
        assert_ne!(pki.ca_pem, TestPki::unrelated_ca_pem());
    }
}
