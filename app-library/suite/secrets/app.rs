use exact_app::{secrets, Error};

#[derive(Default)]
struct SecretsApp;

exact_app::export!(SecretsApp: secretOp);

impl SecretsApp {
    async fn secret_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "read" => Ok(secrets::read_string("token")
                .await?
                .unwrap_or_else(|| "missing".into())),
            "big" => {
                let payload = vec![b'K'; 72 * 1024];
                secrets::write("token", &payload).await?;
                let got = secrets::read("token").await?.unwrap_or_default();
                Ok(format!("big:{}", got.len()))
            }
            "denied" => match secrets::read("ungranted").await {
                Err(err) if err.code == "E_DENIED" => Ok("denied".into()),
                Ok(_) => Err(Error::code("E_BUG", "ungranted key succeeded")),
                Err(err) => Err(err),
            },
            "save" => {
                secrets::write("token", b"after-reload").await?;
                Ok("saved".into())
            }
            "delete" => {
                secrets::delete("token").await?;
                Ok("deleted".into())
            }
            "keys" => {
                let opts = secrets::keys::KeyOptions::new();
                let k1 = secrets::keys::make("hw_key", &opts).await?;
                let k2 = secrets::keys::make("hw_peer", &opts).await?;
                let sig = secrets::keys::sign("hw_key", b"challenge", &opts).await?;
                let s1 = secrets::keys::agree("hw_key", &k2.public_key, &opts).await?;
                let s2 = secrets::keys::agree("hw_peer", &k1.public_key, &opts).await?;
                secrets::keys::delete("hw_key", &opts).await?;
                let gone = secrets::keys::public_key("hw_key").await?.is_none();
                if k1.public_key.len() == 65 && !sig.is_empty() && s1 == s2 && s1.len() == 32 && gone
                {
                    Ok("keys-ok".into())
                } else {
                    Ok("keys-bad".into())
                }
            }
            other => Err(Error::code("E_BAD_OP", other)),
        }
    }
}
