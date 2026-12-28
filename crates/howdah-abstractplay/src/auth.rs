//! Cognito sign-in.
//!
//! The website's app client allows `USER_SRP_AUTH` and not
//! `USER_PASSWORD_AUTH`, and its OAuth redirect is only
//! `play.abstractplay.com`, so a desktop client cannot complete the hosted
//! login. Sign-in is the SRP exchange the website used to do: the password
//! is used locally to prove knowledge of it and is not sent to Abstract
//! Play. The math is `cognito_srp`, a port of the usual client algorithm;
//! it has not been audited.
//!
//! A remembered login stores the refresh token, not the password. Refresh
//! tokens expire (about 30 days on this pool, as the website's notes have
//! it).

use std::collections::HashMap;

use cognito_srp::SrpClient;
use serde_json::{Value, json};

use crate::COGNITO_REGION;
use crate::error::Error;

/// What a successful sign-in or refresh yields. The id token is what
/// `authQuery` expects; the refresh token is what "remember me" keeps.
#[derive(Clone, Debug)]
pub struct Tokens {
    pub id_token: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Cognito's user id for the SRP user, which may be the login name.
    pub username: String,
    /// The `sub` claim: a player's id. `None` when the token has none.
    pub user_id: Option<String>,
}

/// Signs in with the login name and password, against one Cognito app
/// client. Production and the dev server are different pools.
pub async fn login(
    http: &reqwest::Client,
    username: &str,
    password: &str,
    pool_id: &str,
    client_id: &str,
) -> Result<Tokens, Error> {
    let username = username.trim();
    if username.is_empty() || password.is_empty() {
        return Err(Error::Api("enter a login name and a password".into()));
    }
    let srp = SrpClient::new(username, password, pool_id, client_id, None);
    let params = srp.get_auth_params().map_err(|e| Error::Api(e.to_string()))?;
    let started = cognito(
        http,
        "AWSCognitoIdentityProviderService.InitiateAuth",
        json!({
            "AuthFlow": "USER_SRP_AUTH",
            "ClientId": client_id,
            "AuthParameters": params,
        }),
    )
    .await?;
    if started.get("ChallengeName").and_then(Value::as_str) != Some("PASSWORD_VERIFIER") {
        let name = started.get("ChallengeName").and_then(Value::as_str).unwrap_or("none");
        return Err(Error::Api(format!("Abstract Play asked for an unsupported sign-in step ({name})")));
    }
    let challenge = string_map(started.get("ChallengeParameters"))?;
    let responses = srp.process_challenge(challenge).map_err(|e| Error::Api(e.to_string()))?;
    let answered = cognito(
        http,
        "AWSCognitoIdentityProviderService.RespondToAuthChallenge",
        json!({
            "ChallengeName": "PASSWORD_VERIFIER",
            "ClientId": client_id,
            "ChallengeResponses": responses,
        }),
    )
    .await?;
    tokens_from(&answered, None, username)
}

/// Exchanges a refresh token for a new id token. Cognito may not rotate
/// the refresh token; `previous` is kept when the answer has none.
pub async fn refresh(http: &reqwest::Client, refresh_token: &str, client_id: &str) -> Result<Tokens, Error> {
    let answered = cognito(
        http,
        "AWSCognitoIdentityProviderService.InitiateAuth",
        json!({
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "ClientId": client_id,
            "AuthParameters": { "REFRESH_TOKEN": refresh_token },
        }),
    )
    .await?;
    tokens_from(&answered, Some(refresh_token.to_string()), "")
}

async fn cognito(http: &reqwest::Client, target: &str, body: Value) -> Result<Value, Error> {
    let url = format!("https://cognito-idp.{COGNITO_REGION}.amazonaws.com/");
    let response = http
        .post(url)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .json(&body)
        .send()
        .await
        .map_err(|e| Error::Network(e.to_string()))?;
    let status = response.status();
    let text = response.text().await.map_err(|e| Error::Network(e.to_string()))?;
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() {
        let message = value.get("message").and_then(Value::as_str).unwrap_or(text.as_str());
        return Err(Error::Api(message.to_string()));
    }
    Ok(value)
}

fn tokens_from(
    value: &Value,
    previous_refresh: Option<String>,
    fallback_name: &str,
) -> Result<Tokens, Error> {
    let result = value
        .get("AuthenticationResult")
        .ok_or_else(|| Error::Api("sign-in did not return a token".into()))?;
    let id_token = result.get("IdToken").and_then(Value::as_str).unwrap_or("").to_string();
    let access_token = result.get("AccessToken").and_then(Value::as_str).unwrap_or("").to_string();
    if id_token.is_empty() {
        return Err(Error::Api("sign-in did not return a token".into()));
    }
    let refresh_token =
        result.get("RefreshToken").and_then(Value::as_str).map(str::to_string).or(previous_refresh);
    let username = jwt_claim(&id_token, "cognito:username")
        .or_else(|| jwt_claim(&id_token, "name"))
        .unwrap_or_else(|| fallback_name.to_string());
    let user_id = jwt_claim(&id_token, "sub");
    Ok(Tokens { id_token, access_token, refresh_token, username, user_id })
}

/// Unix expiry of an id token, from its payload, without checking the
/// signature. `None` when the token has no `exp`.
pub(crate) fn token_expiry(token: &str) -> Option<i64> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64url(payload)?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get("exp").and_then(Value::as_i64)
}

fn string_map(value: Option<&Value>) -> Result<HashMap<String, String>, Error> {
    let Some(object) = value.and_then(Value::as_object) else {
        return Err(Error::Api("sign-in challenge had no parameters".into()));
    };
    Ok(object.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
}

/// The payload of a JWT, without checking the signature: the token was
/// just received from Cognito over TLS.
fn jwt_claim(token: &str, claim: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64url(payload)?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get(claim).and_then(Value::as_str).map(str::to_string)
}

fn base64url(text: &str) -> Option<Vec<u8>> {
    let mut s = text.replace('-', "+").replace('_', "/");
    while !s.len().is_multiple_of(4) {
        s.push('=');
    }
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let n = decode(bytes[i])? << 18
            | decode(bytes[i + 1])? << 12
            | decode(bytes[i + 2])? << 6
            | decode(bytes[i + 3])?;
        out.push((n >> 16) as u8);
        if bytes[i + 2] != b'=' {
            out.push((n >> 8) as u8);
        }
        if bytes[i + 3] != b'=' {
            out.push(n as u8);
        }
        i += 4;
    }
    Some(out)
}

fn decode(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some((b - b'A') as u32),
        b'a'..=b'z' => Some((b - b'a' + 26) as u32),
        b'0'..=b'9' => Some((b - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        b'=' => Some(0),
        _ => None,
    }
}
