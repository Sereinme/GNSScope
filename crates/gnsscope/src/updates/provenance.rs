//! Verify the signed GitHub Actions statement locally. The selected transport
//! supplies public bytes only. Trust roots ship with the application.
use super::*;
use sigstore_verify::{
    IdentityMatcher, VerificationPolicy, Verifier,
    trust_root::{SIGSTORE_PRODUCTION_TRUSTED_ROOT, TrustedRoot},
    types::{Bundle, Sha256Hash, SignatureContent},
};

const REPO: &str = "https://github.com/Sereinme/GNSScope";

pub(super) fn verify(offer: &Offer, download: &Download) -> Result<(), Failure> {
    let asset = offer.asset.as_ref().ok_or(Failure::Integrity)?;
    let digest = asset.sha256().ok_or(Failure::Integrity)?;
    let url = offer.route.url(&format!(
        "https://api.github.com/repos/Sereinme/GNSScope/attestations/sha256:{digest}"
    ));
    let mut response = connect(|| download.proof.get(&url).call()).map_err(|err| match err {
        ureq::Error::StatusCode(403 | 429) => Failure::RateLimit,
        _ => Failure::Proof,
    })?;
    if response.status() != 200 {
        return Err(Failure::Proof);
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| Failure::Proof)?;
    #[derive(Deserialize)]
    struct Response {
        attestations: Vec<Attestation>,
    }
    #[derive(Deserialize)]
    struct Attestation {
        bundle: Box<serde_json::value::RawValue>,
    }
    let response: Response = serde_json::from_slice(&bytes).map_err(|_| Failure::Proof)?;
    for entry in response.attestations.iter().take(16) {
        if download.cancelled() {
            return Err(Failure::Download);
        }
        if authorized(entry.bundle.get(), &offer.tag, &asset.name, digest) {
            return Ok(());
        }
    }
    Err(Failure::Authenticity)
}

pub(super) fn authorized(json: &str, tag: &str, name: &str, digest: &str) -> bool {
    let reference = format!("refs/tags/{tag}");
    let signer = format!("{REPO}/.github/workflows/release.yml@{reference}");
    let policy = VerificationPolicy::new(
        IdentityMatcher::Uri(signer.clone()),
        "https://token.actions.githubusercontent.com",
    );
    let (Ok(bundle), Ok(hash), Ok(root)) = (
        Bundle::from_json(json),
        Sha256Hash::from_hex(digest),
        TrustedRoot::from_json(SIGSTORE_PRODUCTION_TRUSTED_ROOT),
    ) else {
        return false;
    };
    let Ok(verifier) = Verifier::new(&root) else {
        return false;
    };
    let Ok(verified) = verifier.verify(hash, &bundle, &policy) else {
        return false;
    };
    let Some(cert) = verified.certificate() else {
        return false;
    };
    let ci = &cert.ci_claims;
    if ci.runner_environment.as_deref() != Some("github-hosted")
        || ci.source_repository_uri.as_deref() != Some(REPO)
        || ci.source_repository_identifier.as_deref() != Some("1348430873")
        || ci.source_repository_owner_identifier.as_deref() != Some("73818129")
        || ci.source_repository_ref.as_deref() != Some(&reference)
        || ci.build_signer_uri.as_deref() != Some(&signer)
        || ci.build_trigger.as_deref() != Some("push")
    {
        return false;
    }
    // One release statement covers six artifacts. Bind the digest to this
    // platform's exact file name in the same signed subject.
    let SignatureContent::DsseEnvelope(envelope) = &bundle.content else {
        return false;
    };
    let Ok(statement) = serde_json::from_slice::<serde_json::Value>(envelope.payload.as_bytes())
    else {
        return false;
    };
    let Some(subjects) = statement["subject"].as_array() else {
        return false;
    };
    let mut matching = subjects.iter().filter(|s| s["name"] == name);
    statement["_type"] == "https://in-toto.io/Statement/v1"
        && statement["predicateType"] == "https://slsa.dev/provenance/v1"
        && matching
            .next()
            .is_some_and(|s| s["digest"]["sha256"] == digest)
        && matching.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_statement_binds_each_public_asset_to_its_name_and_tag() {
        // Public bundle from the repository attestation endpoint for v0.8.2.
        let json = include_str!("v0.8.2.sigstore.json");
        let SignatureContent::DsseEnvelope(envelope) = Bundle::from_json(json).unwrap().content
        else {
            panic!()
        };
        let statement: serde_json::Value =
            serde_json::from_slice(envelope.payload.as_bytes()).unwrap();
        let subjects = statement["subject"].as_array().unwrap();
        assert_eq!(subjects.len(), 6);
        for subject in subjects {
            let name = subject["name"].as_str().unwrap();
            let digest = subject["digest"]["sha256"].as_str().unwrap();
            assert!(authorized(json, "v0.8.2", name, digest));
        }
        let name = "GNSScope-v0.8.2-macos-arm64.dmg";
        let hash = "8d1453ec15078b42409f3dc69887636c4a4a90cfb9937205a0ce4bd98b71d7e6";
        assert!(!authorized(json, "v0.8.3", name, hash));
        assert!(!authorized(
            json,
            "v0.8.2",
            "GNSScope-v0.8.2-macos-x86_64.dmg",
            hash
        ));
        assert!(!authorized(json, "v0.8.2", name, &"0".repeat(64)));
        let mut invalid: serde_json::Value = serde_json::from_str(json).unwrap();
        invalid["dsseEnvelope"]["signatures"][0]["sig"] = "YQ==".into();
        assert!(!authorized(&invalid.to_string(), "v0.8.2", name, hash));
    }
}
