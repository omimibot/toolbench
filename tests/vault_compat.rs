// Generated once with Toolbench's Go vault and auth2fa packages at 7314b09.
// The URIs and both sets of codes below came from Go's Account.URI and Code.
use data_encoding::BASE64;
use ring::{aead, pbkdf2};
use serde_json::{json, Value};
use std::fs;
use toolbench::{
    auth2fa,
    vault::{Manager, Note},
};

const PASSWORD: &str = "password";
const GO_VAULT: &[u8] = include_bytes!("fixtures/go-vault.json");
const ACCOUNTS: [(&str, &str, &str, &str); 3] = [
    ("a819f60222a2badf9d505352b9b9d9bc", "otpauth://totp/Work:alice?algorithm=SHA256&digits=8&issuer=Work&period=60&secret=JBSWY3DPEHPK3PXP", "71205722", "23069869"),
    ("4b198801e448d58c36fa2a0a7f2c3e5e", "otpauth://hotp/X:test?counter=41&issuer=X&secret=MZXW6", "991785", "991785"),
    ("50c3aa873893ef04bf9c7cb0124db5c1", "otpauth://totp/Steam:bob?encoder=steam&issuer=Steam&secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", "R87JJ", "NHTB6"),
];

#[test]
fn reads_go_vault() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.json");
    fs::write(&path, GO_VAULT).unwrap();
    let mut vault = Manager::new(path).unwrap();
    let token = vault.unlock(PASSWORD).unwrap();
    let codes = vault.codes(&token).unwrap();
    let accounts = codes["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), ACCOUNTS.len());
    for (entry, (id, expected, first, second)) in accounts.iter().zip(ACCOUNTS) {
        assert_eq!(entry["id"], id);
        let uri = vault.uri(&token, id).unwrap();
        assert_eq!(uri, expected);
        let account = auth2fa::parse(&uri).unwrap();
        assert_eq!(account.code(1_700_000_000), first);
        assert_eq!(account.code(1_700_000_060), second);
    }
    assert_eq!(accounts[1]["counter"], "41");
    assert_eq!(
        json!(vault.notes(&token).unwrap()),
        json!([{
            "id":"eb1fac76bc0e001f0524b75c708ede62", "title":"private",
            "tags":["tag"], "body":"hello 世界", "updated_at":"2026-12-19T20:16:15.73815177Z"
        }])
    );
}

// Read v1 independently of Rust's Envelope so a writer/reader change can't
// silently break Go compatibility. Each sealed field is nonce || ciphertext || tag.
fn read_v1(bytes: &[u8]) -> Value {
    let e: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(
        e,
        json!({"version":1,"iterations":600000,"salt":e["salt"],
        "wrapped":e["wrapped"],"payload":e["payload"]})
    );
    let decode = |field: &str| {
        BASE64
            .decode(e[field].as_str().unwrap().as_bytes())
            .unwrap()
    };
    let salt = decode("salt");
    assert_eq!(salt.len(), 16);
    let mut key = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        600_000.try_into().unwrap(),
        &salt,
        PASSWORD.as_bytes(),
        &mut key,
    );
    let header = format!(
        r#"{{"version":1,"iterations":600000,"salt":{}}}"#,
        e["salt"]
    );
    let open = |key: &[u8], field: &str| {
        let key = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).unwrap());
        let mut sealed = decode(field);
        let (nonce, data) = sealed.split_at_mut(12);
        key.open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).unwrap(),
            aead::Aad::from(header.as_bytes()),
            data,
        )
        .unwrap()
        .to_vec()
    };
    let data_key = open(&key, "wrapped");
    serde_json::from_slice(&open(&data_key, "payload")).unwrap()
}

#[test]
fn writes_go_v1_envelope_and_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.json");
    let mut vault = Manager::new(path.clone()).unwrap();
    vault.init(PASSWORD).unwrap();
    let token = vault.unlock(PASSWORD).unwrap();
    vault
        .add(&token, vec![auth2fa::parse(ACCOUNTS[1].1).unwrap()])
        .unwrap();
    let legacy = read_v1(&fs::read(&path).unwrap());
    assert_eq!(legacy.as_array().unwrap().len(), 1);
    let mut expected = read_v1(GO_VAULT)["accounts"][1].clone();
    expected["id"] = legacy[0]["id"].clone();
    assert_eq!(legacy[0], expected);
    let note = vault
        .edit_note(
            &token,
            Note {
                id: String::new(),
                title: "private".into(),
                tags: vec!["tag".into()],
                body: "hello 世界".into(),
                updated_at: String::new(),
            },
            false,
        )
        .unwrap();
    let payload = read_v1(&fs::read(&path).unwrap());
    assert_eq!(payload, json!({"accounts":legacy,"notes":[note]}));
}
