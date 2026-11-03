use crate::paths;
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
const ROOT_CERTIFICATE_FILE: &str = "root-certificate.pem";
const ROOT_KEY_FILE: &str = "root-key.pem";
const ROOT_VALIDITY_DAYS: u64 = 1095;
const LEAF_VALIDITY_DAYS: u64 = 7;
const BACKDATE_SECONDS: u64 = 3600;
const LEAF_CACHE_CAPACITY: usize = 256;
const FILE_SIZE_LIMIT: u64 = 64 * 1024;
#[derive(Debug)]
pub enum CertificateAuthorityError {
    NoStateDirectory,
    Io(std::io::Error),
    Certificate(rcgen::Error),
    Tls(rustls::Error),
    Malformed(&'static str),
}
impl std::fmt::Display for CertificateAuthorityError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoStateDirectory => {
                write!(formatter, "no state directory to keep the proxy root in")
            }
            Self::Io(error) => write!(formatter, "reading or writing the proxy root: {error}"),
            Self::Certificate(error) => write!(formatter, "minting a certificate: {error}"),
            Self::Tls(error) => write!(formatter, "loading a certificate into rustls: {error}"),
            Self::Malformed(what) => write!(formatter, "the stored proxy root is unusable: {what}"),
        }
    }
}
impl std::error::Error for CertificateAuthorityError {}
impl From<std::io::Error> for CertificateAuthorityError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<rcgen::Error> for CertificateAuthorityError {
    fn from(error: rcgen::Error) -> Self {
        Self::Certificate(error)
    }
}
impl From<rustls::Error> for CertificateAuthorityError {
    fn from(error: rustls::Error) -> Self {
        Self::Tls(error)
    }
}
pub struct CertificateAuthority {
    root: Root,
    provider: Arc<CryptoProvider>,
    leaves: Mutex<LeafCache>,
}
struct Root {
    issuer: Issuer<'static, KeyPair>,
    certificate_pem: String,
    fingerprint: String,
    expires_at: jiff::Timestamp,
}
impl std::fmt::Debug for CertificateAuthority {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CertificateAuthority")
            .field("fingerprint", &self.root.fingerprint)
            .field("expires_at", &self.root.expires_at)
            .field("cached_leaves", &self.cached_leaf_count())
            .finish_non_exhaustive()
    }
}
impl CertificateAuthority {
    pub fn load_or_create() -> Result<Self, CertificateAuthorityError> {
        let directory = paths::state_dir()
            .ok_or(CertificateAuthorityError::NoStateDirectory)?
            .join("proxy");
        Self::load_or_create_in(&directory)
    }
    pub fn load_or_create_in(directory: &Path) -> Result<Self, CertificateAuthorityError> {
        Self::open(directory, LEAF_CACHE_CAPACITY)
    }
    pub fn regenerate_in(directory: &Path) -> Result<Self, CertificateAuthorityError> {
        let _ = std::fs::remove_file(directory.join(ROOT_CERTIFICATE_FILE));
        let _ = std::fs::remove_file(directory.join(ROOT_KEY_FILE));
        Self::load_or_create_in(directory)
    }
    pub fn configuration_for_host(
        &self,
        host: &str,
    ) -> Result<Arc<ServerConfig>, CertificateAuthorityError> {
        let host = normalise_host(host);
        let mut cache = self
            .leaves
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(configuration) = cache.get(&host) {
            return Ok(configuration);
        }
        let configuration = Arc::new(self.configuration_for(&host)?);
        cache.insert(host, configuration.clone());
        Ok(configuration)
    }
    pub fn root_certificate_pem(&self) -> &str {
        &self.root.certificate_pem
    }
    pub fn root_fingerprint(&self) -> &str {
        &self.root.fingerprint
    }
    pub fn root_expires_at(&self) -> jiff::Timestamp {
        self.root.expires_at
    }
    pub fn cached_leaf_count(&self) -> usize {
        self.leaves
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entries
            .len()
    }
    fn open(directory: &Path, capacity: usize) -> Result<Self, CertificateAuthorityError> {
        let certificate_path = directory.join(ROOT_CERTIFICATE_FILE);
        let key_path = directory.join(ROOT_KEY_FILE);
        if !certificate_path.is_file() || !key_path.is_file() {
            generate_root(directory, &certificate_path, &key_path)?;
        }
        let root = load_root(&certificate_path, &key_path)?;
        Ok(Self {
            root,
            provider: Arc::new(rustls::crypto::ring::default_provider()),
            leaves: Mutex::new(LeafCache::new(capacity)),
        })
    }
    fn mint(&self, host: &str) -> Result<(Certificate, KeyPair), CertificateAuthorityError> {
        let key = KeyPair::generate()?;
        let mut params = CertificateParams::default();
        params.subject_alt_names = vec![match host.parse::<std::net::IpAddr>() {
            Ok(address) => SanType::IpAddress(address),
            Err(_) => SanType::DnsName(host.try_into()?),
        }];
        params.distinguished_name = rcgen::DistinguishedName::new();
        params
            .distinguished_name
            .push(DnType::CommonName, truncate_chars(host, 64));
        params
            .distinguished_name
            .push(DnType::OrganizationName, "recon proxy");
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        apply_validity(&mut params, LEAF_VALIDITY_DAYS);
        let certificate = params.signed_by(&key, &self.root.issuer)?;
        Ok((certificate, key))
    }
    fn configuration_for(&self, host: &str) -> Result<ServerConfig, CertificateAuthorityError> {
        let (certificate, key) = self.mint(host)?;
        let chain = vec![certificate.der().clone()];
        let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let mut configuration = ServerConfig::builder_with_provider(self.provider.clone())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(chain, private)?;
        configuration.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Ok(configuration)
    }
}
struct LeafCache {
    entries: HashMap<String, CachedLeaf>,
    capacity: usize,
    clock: u64,
}
struct CachedLeaf {
    configuration: Arc<ServerConfig>,
    last_used: u64,
}
impl LeafCache {
    fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            capacity: capacity.max(1),
            clock: 0,
        }
    }
    fn get(&mut self, host: &str) -> Option<Arc<ServerConfig>> {
        self.clock += 1;
        let clock = self.clock;
        let entry = self.entries.get_mut(host)?;
        entry.last_used = clock;
        Some(entry.configuration.clone())
    }
    fn insert(&mut self, host: String, configuration: Arc<ServerConfig>) {
        while self.entries.len() >= self.capacity {
            let Some(stalest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(host, _)| host.clone())
            else {
                break;
            };
            self.entries.remove(&stalest);
        }
        self.clock += 1;
        self.entries.insert(
            host,
            CachedLeaf {
                configuration,
                last_used: self.clock,
            },
        );
    }
}
fn generate_root(
    directory: &Path,
    certificate_path: &Path,
    key_path: &Path,
) -> Result<(), CertificateAuthorityError> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::default();
    params.distinguished_name = rcgen::DistinguishedName::new();
    params.distinguished_name.push(
        DnType::CommonName,
        truncate_chars(&format!("recon proxy CA ({})", machine_name()), 64),
    );
    params
        .distinguished_name
        .push(DnType::OrganizationName, "recon");
    params.distinguished_name.push(
        DnType::OrganizationalUnitName,
        "Intercepting proxy root - decrypts TLS on this machine",
    );
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    apply_validity(&mut params, ROOT_VALIDITY_DAYS);
    let certificate = params.self_signed(&key)?;
    std::fs::create_dir_all(directory)?;
    restrict(directory, 0o700)?;
    paths::write_atomically(certificate_path, &certificate.pem())?;
    paths::write_atomically(key_path, &key.serialize_pem())?;
    restrict(key_path, 0o600)?;
    Ok(())
}
fn load_root(certificate_path: &Path, key_path: &Path) -> Result<Root, CertificateAuthorityError> {
    let certificate_pem = paths::read_bounded(certificate_path, FILE_SIZE_LIMIT).ok_or(
        CertificateAuthorityError::Malformed("the certificate is missing or implausibly large"),
    )?;
    let key_pem = paths::read_bounded(key_path, FILE_SIZE_LIMIT).ok_or(
        CertificateAuthorityError::Malformed("the key is missing or implausibly large"),
    )?;
    let certificate = rustls_pemfile::certs(&mut certificate_pem.as_bytes())
        .next()
        .transpose()?
        .ok_or(CertificateAuthorityError::Malformed(
            "no CERTIFICATE block in the certificate file",
        ))?;
    let key = KeyPair::from_pem(&key_pem)?;
    let issuer = Issuer::from_ca_cert_pem(&certificate_pem, key)?;
    let expires_at = not_after_of(&certificate).ok_or(CertificateAuthorityError::Malformed(
        "the certificate has no readable expiry",
    ))?;
    Ok(Root {
        issuer,
        fingerprint: fingerprint_of(&certificate),
        expires_at,
        certificate_pem,
    })
}
fn restrict(path: &Path, mode: u32) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}
fn apply_validity(params: &mut CertificateParams, days: u64) {
    let epoch = rcgen::date_time_ymd(1970, 1, 1);
    let now = jiff::Timestamp::now().as_second().max(0) as u64;
    params.not_before =
        epoch + std::time::Duration::from_secs(now.saturating_sub(BACKDATE_SECONDS));
    params.not_after = epoch + std::time::Duration::from_secs(now + days * 24 * 60 * 60);
}
fn fingerprint_of(certificate: &CertificateDer<'_>) -> String {
    let digest = match &rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256 {
        rustls::SupportedCipherSuite::Tls13(suite) => suite.common.hash_provider.hash(certificate),
        _ => return String::new(),
    };
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}
fn not_after_of(der: &[u8]) -> Option<jiff::Timestamp> {
    let (_, certificate) = x509_parser::parse_x509_certificate(der).ok()?;
    jiff::Timestamp::from_second(certificate.validity().not_after.timestamp()).ok()
}
fn normalise_host(host: &str) -> String {
    let host = host.trim();
    let host = if let Some(inner) = host.strip_prefix('[') {
        inner.split(']').next().unwrap_or(inner)
    } else if host.parse::<std::net::IpAddr>().is_ok() {
        host
    } else {
        match host.rsplit_once(':') {
            Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
                name
            }
            _ => host,
        }
    };
    host.trim_end_matches('.').to_ascii_lowercase()
}
fn machine_name() -> String {
    let from_command = ["/bin/hostname", "/usr/bin/hostname"]
        .into_iter()
        .filter(|path| Path::new(path).is_file())
        .find_map(|path| {
            let output = std::process::Command::new(path).output().ok()?;
            String::from_utf8(output.stdout).ok()
        });
    let raw = from_command
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_default();
    let cleaned: String = raw
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "unknown machine".to_string()
    } else {
        cleaned
    }
}
fn truncate_chars(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use rustls::RootCertStore;
    use rustls::client::WebPkiServerVerifier;
    use rustls::client::danger::ServerCertVerifier;
    use rustls::pki_types::{ServerName, UnixTime};
    use std::sync::Arc;
    use x509_parser::certificate::X509Certificate;
    use x509_parser::extensions::GeneralName;
    fn fresh_authority() -> (tempfile::TempDir, CertificateAuthority) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let authority =
            CertificateAuthority::load_or_create_in(directory.path()).expect("a generated CA");
        (directory, authority)
    }
    fn root_of(authority: &CertificateAuthority) -> CertificateDer<'static> {
        rustls_pemfile::certs(&mut authority.root_certificate_pem().as_bytes())
            .next()
            .expect("a PEM block")
            .expect("a certificate")
    }
    fn verify(
        leaf: &CertificateDer<'_>,
        root: &CertificateDer<'_>,
        name: &str,
    ) -> Result<(), rustls::Error> {
        let mut roots = RootCertStore::empty();
        roots.add(root.clone()).expect("the root is a trust anchor");
        let verifier = WebPkiServerVerifier::builder_with_provider(
            Arc::new(roots),
            Arc::new(rustls::crypto::ring::default_provider()),
        )
        .build()
        .expect("a verifier");
        verifier
            .verify_server_cert(
                leaf,
                &[],
                &ServerName::try_from(name)
                    .expect("a server name")
                    .to_owned(),
                &[],
                UnixTime::now(),
            )
            .map(|_| ())
    }
    fn parsed(der: &[u8]) -> X509Certificate<'_> {
        let (trailing, certificate) =
            x509_parser::parse_x509_certificate(der).expect("a certificate");
        assert!(trailing.is_empty(), "nothing should follow a certificate");
        certificate
    }
    fn sole_subject_alt_name<'a>(certificate: &'a X509Certificate<'a>) -> &'a GeneralName<'a> {
        let san = certificate
            .subject_alternative_name()
            .expect("a readable SAN")
            .expect("a SAN");
        assert_eq!(
            san.value.general_names.len(),
            1,
            "a leaf names exactly one host"
        );
        &san.value.general_names[0]
    }
    #[test]
    fn the_root_is_a_ca_that_can_only_sign_certificates() {
        let (_directory, authority) = fresh_authority();
        let root = root_of(&authority);
        let certificate = parsed(&root);
        let constraints = certificate
            .basic_constraints()
            .expect("readable basic constraints")
            .expect("basic constraints");
        assert!(
            constraints.critical,
            "basicConstraints on a CA must be critical"
        );
        assert!(constraints.value.ca, "cA must be TRUE");
        assert_eq!(
            constraints.value.path_len_constraint,
            Some(0),
            "pathlen must be the 0 we set: this root signs leaves and nothing else"
        );
        let usage = certificate
            .key_usage()
            .expect("readable key usage")
            .expect("key usage");
        assert!(usage.critical, "keyUsage on a CA must be critical");
        assert!(usage.value.key_cert_sign() && usage.value.crl_sign());
        assert_eq!(
            usage.value.flags,
            (1 << 5) | (1 << 6),
            "keyCertSign and cRLSign, and nothing else"
        );
        assert!(
            certificate
                .extended_key_usage()
                .expect("readable")
                .is_none(),
            "a root that could also be a server is a root doing too much"
        );
        assert!(
            certificate
                .subject_alternative_name()
                .expect("readable")
                .is_none(),
            "a root is not valid for any host"
        );
        let subject = certificate.subject().to_string();
        assert!(
            subject.contains("recon proxy CA"),
            "a stranger in Keychain Access gets a name, not a guess: {subject}"
        );
    }
    #[test]
    fn a_minted_leaf_verifies_against_the_root() {
        let (_directory, authority) = fresh_authority();
        let root = root_of(&authority);
        let (leaf, _key) = authority.mint("example.com").expect("a leaf");
        verify(leaf.der(), &root, "example.com").expect("the leaf should verify");
        let (_other_directory, other) = fresh_authority();
        assert!(
            verify(leaf.der(), &root_of(&other), "example.com").is_err(),
            "a leaf must not verify against a root that did not sign it"
        );
        assert!(
            verify(leaf.der(), &root, "other.example.com").is_err(),
            "a leaf must only be good for the name it was minted for"
        );
        let certificate = parsed(leaf.der());
        let purposes = certificate
            .extended_key_usage()
            .expect("a readable EKU")
            .expect("an EKU");
        assert!(purposes.value.server_auth);
        assert!(
            !purposes.value.any
                && !purposes.value.client_auth
                && !purposes.value.code_signing
                && !purposes.value.email_protection
                && !purposes.value.time_stamping
                && !purposes.value.ocsp_signing
                && purposes.value.other.is_empty(),
            "serverAuth, and only serverAuth"
        );
        let usage = certificate
            .key_usage()
            .expect("a readable key usage")
            .expect("a key usage");
        assert_eq!(
            usage.value.flags,
            1 << 0,
            "digitalSignature is all an ECDSA server key does; keyEncipherment is the              RSA habit"
        );
        assert!(!certificate.is_ca(), "a leaf signs nothing");
    }
    #[test]
    fn a_leaf_names_a_host_by_dns_and_an_address_by_ip() {
        let (_directory, authority) = fresh_authority();
        let root = root_of(&authority);
        let (named, _) = authority.mint("example.com").expect("a leaf");
        let named = parsed(named.der());
        match sole_subject_alt_name(&named) {
            GeneralName::DNSName(name) => assert_eq!(*name, "example.com"),
            other => panic!("a hostname belongs in a dNSName, got {other:?}"),
        }
        let (addressed, _) = authority.mint("127.0.0.1").expect("a leaf");
        let parsed_address = parsed(addressed.der());
        match sole_subject_alt_name(&parsed_address) {
            GeneralName::IPAddress(octets) => assert_eq!(*octets, [127u8, 0, 0, 1]),
            other => panic!("an address belongs in an iPAddress, got {other:?}"),
        }
        verify(addressed.der(), &root, "127.0.0.1").expect("the address leaf should verify");
    }
    #[test]
    fn a_leaf_is_named_for_exactly_one_host_and_never_a_wildcard() {
        let (_directory, authority) = fresh_authority();
        let root = root_of(&authority);
        let (leaf, _) = authority.mint("api.example.com").expect("a leaf");
        let certificate = parsed(leaf.der());
        match sole_subject_alt_name(&certificate) {
            GeneralName::DNSName(name) => {
                assert_eq!(*name, "api.example.com", "no wildcard is ever issued")
            }
            other => panic!("expected a dNSName, got {other:?}"),
        }
        verify(leaf.der(), &root, "api.example.com").expect("its own name");
        assert!(
            verify(leaf.der(), &root, "other.example.com").is_err(),
            "a sibling of the same parent must not be covered"
        );
    }
    #[test]
    fn the_cache_is_shared_per_host_and_evicts_the_stalest() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let authority = CertificateAuthority::open(directory.path(), 3).expect("a CA");
        let first = authority
            .configuration_for_host("one.example.com")
            .expect("a leaf");
        let again = authority
            .configuration_for_host("one.example.com")
            .expect("the same leaf");
        assert!(
            Arc::ptr_eq(&first, &again),
            "the same host must not be minted twice"
        );
        let second = authority
            .configuration_for_host("two.example.com")
            .expect("a leaf");
        assert!(
            !Arc::ptr_eq(&first, &second),
            "different hosts get different certificates"
        );
        for spelling in ["ONE.example.com", "one.example.com:443", "one.example.com."] {
            assert!(
                Arc::ptr_eq(&first, &authority.configuration_for_host(spelling).unwrap()),
                "{spelling} is one.example.com"
            );
        }
        assert_eq!(authority.cached_leaf_count(), 2);
        let _third = authority
            .configuration_for_host("three.example.com")
            .expect("a leaf");
        assert_eq!(authority.cached_leaf_count(), 3);
        assert!(Arc::ptr_eq(
            &first,
            &authority.configuration_for_host("one.example.com").unwrap()
        ));
        let _fourth = authority
            .configuration_for_host("four.example.com")
            .expect("a leaf");
        assert_eq!(authority.cached_leaf_count(), 3, "the bound holds");
        assert!(
            Arc::ptr_eq(
                &first,
                &authority.configuration_for_host("one.example.com").unwrap()
            ),
            "the host in use survives"
        );
        assert!(
            !Arc::ptr_eq(
                &second,
                &authority.configuration_for_host("two.example.com").unwrap()
            ),
            "the least recently used host is the one that went"
        );
    }
    #[test]
    fn many_tasks_asking_at_once_get_one_certificate() {
        let (_directory, authority) = fresh_authority();
        let authority = Arc::new(authority);
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let authority = authority.clone();
                std::thread::spawn(move || {
                    authority
                        .configuration_for_host("busy.example.com")
                        .expect("a leaf")
                })
            })
            .collect();
        let configurations: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().expect("a thread"))
            .collect();
        for configuration in &configurations[1..] {
            assert!(
                Arc::ptr_eq(&configurations[0], configuration),
                "a race for one host must still mint one certificate"
            );
        }
        assert_eq!(authority.cached_leaf_count(), 1);
    }
    #[test]
    fn the_root_survives_a_round_trip_through_the_filesystem() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let original_root;
        let original_fingerprint;
        {
            let authority =
                CertificateAuthority::load_or_create_in(directory.path()).expect("a new CA");
            original_root = root_of(&authority);
            original_fingerprint = authority.root_fingerprint().to_string();
        }
        let reloaded = CertificateAuthority::load_or_create_in(directory.path()).expect("a load");
        assert_eq!(
            root_of(&reloaded),
            original_root,
            "loading must not mint a second root"
        );
        assert_eq!(reloaded.root_fingerprint(), original_fingerprint);
        let (leaf, _) = reloaded.mint("example.com").expect("a leaf");
        verify(leaf.der(), &original_root, "example.com")
            .expect("a leaf from the reloaded CA must chain to the original root");
    }
    #[test]
    fn the_key_is_readable_only_by_its_owner() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let _authority = CertificateAuthority::load_or_create_in(directory.path()).expect("a CA");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: std::path::PathBuf| {
                std::fs::metadata(path)
                    .expect("the path exists")
                    .permissions()
                    .mode()
                    & 0o777
            };
            assert_eq!(
                mode(directory.path().join(ROOT_KEY_FILE)),
                0o600,
                "the signing key is the whole secret"
            );
            assert_eq!(
                mode(directory.path().to_path_buf()),
                0o700,
                "and nobody else needs to list the directory either"
            );
        }
    }
    #[test]
    fn the_certificate_exports_but_the_key_does_not() {
        let (directory, authority) = fresh_authority();
        let exported = authority.root_certificate_pem();
        assert!(exported.starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(
            !exported.contains("PRIVATE KEY"),
            "the export is the half that is meant to be copied around"
        );
        let stored_key = std::fs::read_to_string(directory.path().join(ROOT_KEY_FILE))
            .expect("the key file exists");
        assert!(stored_key.contains("PRIVATE KEY"));
        assert!(!exported.contains(stored_key.trim()));
    }
    #[test]
    fn the_fingerprint_and_expiry_are_read_from_the_certificate() {
        let (_directory, authority) = fresh_authority();
        let fingerprint = authority.root_fingerprint();
        assert_eq!(
            fingerprint.len(),
            32 * 3 - 1,
            "SHA-256, as 32 colon-separated pairs"
        );
        assert!(
            fingerprint
                .chars()
                .all(|c| c == ':' || (c.is_ascii_hexdigit() && !c.is_ascii_lowercase()))
        );
        assert_ne!(
            fingerprint,
            fresh_authority().1.root_fingerprint(),
            "two roots do not share a fingerprint"
        );
        let now = jiff::Timestamp::now();
        let expected = ROOT_VALIDITY_DAYS as i64 * 24 * 60 * 60;
        let actual = authority.root_expires_at().as_second() - now.as_second();
        assert!(
            (actual - expected).abs() < 120,
            "expected about {expected}s of validity, read {actual}s"
        );
        assert!(authority.root_expires_at() > now);
    }
    #[test]
    fn a_leaf_outlives_the_session_but_not_much_more() {
        let (_directory, authority) = fresh_authority();
        let (leaf, _) = authority.mint("example.com").expect("a leaf");
        let expiry = not_after_of(leaf.der()).expect("a readable expiry");
        let lifetime = expiry.as_second() - jiff::Timestamp::now().as_second();
        assert!(
            lifetime > 0 && lifetime <= (LEAF_VALIDITY_DAYS as i64 + 1) * 24 * 60 * 60,
            "a leaf lives about a week, not a year"
        );
        assert!(
            expiry < authority.root_expires_at(),
            "a leaf must not outlive the root that signed it"
        );
    }
    #[test]
    fn hosts_are_normalised_before_they_reach_the_cache() {
        assert_eq!(normalise_host("Example.COM"), "example.com");
        assert_eq!(normalise_host("example.com."), "example.com");
        assert_eq!(normalise_host("example.com:8443"), "example.com");
        assert_eq!(normalise_host("  example.com:443 "), "example.com");
        assert_eq!(normalise_host("127.0.0.1:8080"), "127.0.0.1");
        assert_eq!(normalise_host("[::1]:8443"), "::1");
        assert_eq!(normalise_host("::1"), "::1");
        assert_eq!(normalise_host("example.com:http"), "example.com:http");
    }
    #[test]
    fn the_default_location_follows_xdg_and_never_the_real_state_directory() {
        let _guard = crate::paths::tests::env_lock();
        let directory = tempfile::tempdir().expect("a temporary directory");
        let saved = std::env::var_os("XDG_STATE_HOME");
        unsafe { std::env::set_var("XDG_STATE_HOME", directory.path()) };
        let authority = CertificateAuthority::load_or_create().expect("a CA");
        assert!(
            directory
                .path()
                .join(crate::paths::CONFIG_NAMESPACE)
                .join("proxy")
                .join(ROOT_KEY_FILE)
                .is_file(),
            "the key lands under the state directory and nowhere else"
        );
        assert!(!authority.root_fingerprint().is_empty());
        match saved {
            Some(value) => unsafe { std::env::set_var("XDG_STATE_HOME", value) },
            None => unsafe { std::env::remove_var("XDG_STATE_HOME") },
        }
    }
    #[test]
    fn regenerating_replaces_the_root_with_a_fresh_one() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let first = CertificateAuthority::load_or_create_in(directory.path()).expect("a CA");
        let old_fingerprint = first.root_fingerprint().to_string();
        let old_root = root_of(&first);
        let second = CertificateAuthority::regenerate_in(directory.path()).expect("a new CA");
        assert_ne!(
            second.root_fingerprint(),
            old_fingerprint,
            "regenerating mints a different root"
        );
        let (leaf, _) = second.mint("example.com").expect("a leaf");
        assert!(
            verify(leaf.der(), &old_root, "example.com").is_err(),
            "leaves from the new root do not chain to the old one"
        );
        let reloaded = CertificateAuthority::load_or_create_in(directory.path()).expect("a reload");
        assert_eq!(
            reloaded.root_fingerprint(),
            second.root_fingerprint(),
            "the regenerated root is the one now on disk"
        );
    }
    #[test]
    fn a_corrupt_root_is_reported_rather_than_served() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let _authority = CertificateAuthority::load_or_create_in(directory.path()).expect("a CA");
        std::fs::write(directory.path().join(ROOT_CERTIFICATE_FILE), "not a pem")
            .expect("a write over the certificate");
        let error = CertificateAuthority::load_or_create_in(directory.path())
            .expect_err("a corrupt certificate is not usable");
        assert!(
            matches!(error, CertificateAuthorityError::Malformed(_)),
            "got {error}"
        );
    }
}
