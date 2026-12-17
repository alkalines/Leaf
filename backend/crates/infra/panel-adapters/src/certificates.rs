//! Self-signed and Let's Encrypt certificate issuance.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use domain_platform::{CertificateIssuer, IssuedCertificate};
use instant_acme::{
    Account, ChallengeType, Identifier, LetsEncrypt, NewAccount, NewOrder, OrderStatus, RetryPolicy,
};
use leaf_kernel::error::DomainError;
use rcgen::{CertificateParams, DnType, KeyPair};

/// HTTP-01 challenge responses, keyed by token, for the well-known route to
/// serve while an order is being validated.
#[derive(Debug, Default)]
pub struct AcmeChallenges {
    answers: Mutex<HashMap<String, String>>,
}

impl AcmeChallenges {
    /// Record the answer for a token.
    pub fn insert(&self, token: String, answer: String) {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token, answer);
    }

    /// Read the answer for a token, when a challenge is in flight.
    #[must_use]
    pub fn get(&self, token: &str) -> Option<String> {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(token)
            .cloned()
    }

    /// Drop every recorded answer once the order is finished.
    pub fn clear(&self) {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

/// Issues self-signed certificates locally and Let's Encrypt certificates
/// through ACME HTTP-01.
pub struct CertificateService {
    challenges: Arc<AcmeChallenges>,
    staging: bool,
}

impl CertificateService {
    /// Build the issuer over a shared challenge store.
    #[must_use]
    pub fn new(challenges: Arc<AcmeChallenges>, staging: bool) -> Self {
        Self {
            challenges,
            staging,
        }
    }

    fn self_signed(domain: &str) -> Result<IssuedCertificate, DomainError> {
        let key =
            KeyPair::generate().map_err(|error| DomainError::unavailable(error.to_string()))?;
        let mut params = CertificateParams::new(vec![domain.to_owned()])
            .map_err(|error| DomainError::validation("domain", error.to_string()))?;
        params
            .distinguished_name
            .push(DnType::CommonName, domain.to_owned());
        let certificate = params
            .self_signed(&key)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let expires_at = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 365);
        Ok(IssuedCertificate {
            certificate_pem: certificate.pem(),
            private_key_pem: key.serialize_pem(),
            issuer: "self-signed".to_owned(),
            expires_at,
            self_signed: true,
        })
    }

    async fn lets_encrypt(
        &self,
        domain: &str,
        staging: bool,
    ) -> Result<IssuedCertificate, DomainError> {
        let directory_url = if staging {
            LetsEncrypt::Staging.url()
        } else {
            LetsEncrypt::Production.url()
        };
        let (account, _credentials) = Account::builder()
            .map_err(|error| DomainError::unavailable(error.to_string()))?
            .create(
                &NewAccount {
                    contact: &[],
                    terms_of_service_agreed: true,
                    only_return_existing: false,
                },
                directory_url.to_owned(),
                None,
            )
            .await
            .map_err(|error| DomainError::unavailable(format!("acme account: {error}")))?;

        let identifiers = [Identifier::Dns(domain.to_owned())];
        let mut order = account
            .new_order(&NewOrder::new(&identifiers))
            .await
            .map_err(|error| DomainError::unavailable(format!("acme order: {error}")))?;

        {
            let mut authorizations = order.authorizations();
            while let Some(result) = authorizations.next().await {
                let mut authorization = result
                    .map_err(|error| DomainError::unavailable(format!("acme authz: {error}")))?;
                let Some(mut challenge) = authorization.challenge(ChallengeType::Http01) else {
                    return Err(DomainError::unavailable(
                        "acme server offered no HTTP-01 challenge",
                    ));
                };
                self.challenges.insert(
                    challenge.token.clone(),
                    challenge.key_authorization().as_str().to_owned(),
                );
                challenge.set_ready().await.map_err(|error| {
                    DomainError::unavailable(format!("acme challenge: {error}"))
                })?;
            }
        }

        let status = order
            .poll_ready(&RetryPolicy::new())
            .await
            .map_err(|error| DomainError::unavailable(format!("acme validation: {error}")))?;
        if status != OrderStatus::Ready {
            self.challenges.clear();
            return Err(DomainError::unavailable("acme order did not become ready"));
        }

        let key =
            KeyPair::generate().map_err(|error| DomainError::unavailable(error.to_string()))?;
        let params = CertificateParams::new(vec![domain.to_owned()])
            .map_err(|error| DomainError::validation("domain", error.to_string()))?;
        let csr = params
            .serialize_request(&key)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        order
            .finalize_csr(csr.der())
            .await
            .map_err(|error| DomainError::unavailable(format!("acme finalize: {error}")))?;
        let chain = order
            .poll_certificate(&RetryPolicy::new())
            .await
            .map_err(|error| DomainError::unavailable(format!("acme certificate: {error}")))?;
        self.challenges.clear();

        let expires_at = certificate_expiry(&chain)
            .unwrap_or_else(|| jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 90));
        Ok(IssuedCertificate {
            certificate_pem: chain,
            private_key_pem: key.serialize_pem(),
            issuer: "Let's Encrypt".to_owned(),
            expires_at,
            self_signed: false,
        })
    }
}

fn certificate_expiry(chain: &str) -> Option<jiff::Timestamp> {
    let (_, pem) = x509_parser::pem::parse_x509_pem(chain.as_bytes()).ok()?;
    let (_, certificate) = x509_parser::parse_x509_certificate(&pem.contents).ok()?;
    let seconds = certificate.validity().not_after.timestamp();
    jiff::Timestamp::from_second(seconds).ok()
}

#[async_trait::async_trait]
impl CertificateIssuer for CertificateService {
    async fn issue_self_signed(&self, domain: &str) -> Result<IssuedCertificate, DomainError> {
        Self::self_signed(domain)
    }

    async fn issue_lets_encrypt(&self, domain: &str) -> Result<IssuedCertificate, DomainError> {
        self.lets_encrypt(domain, self.staging).await
    }
}
