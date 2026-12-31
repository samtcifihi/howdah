//! Cognito sign-in.
//!
//! Cognito's USER_SRP_AUTH uses a local password proof. It is a direct
//! user-pool API flow, separate from hosted OAuth. See docs/ABSTRACT-PLAY.md.
//! SRP is provided by cognito_srp; Howdah does not implement the math.
//!
//! A remembered login stores the refresh token, not the password. Refresh
//! lifetimes are chosen by the pool administrator.

use std::collections::HashMap;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cognito_srp::SrpClient;
use serde_json::{Value, json};

use crate::COGNITO_REGION;
use crate::error::Error;

/// What a successful sign-in or refresh yields. The id token is what
/// `authQuery` expects; the refresh token is what "remember me" keeps.
#[derive(Clone)]
pub struct Tokens {
    pub id_token: String,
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
    let params = srp
        .get_auth_params()
        .map_err(|_| Error::Api("could not prepare the Cognito password proof".into()))?;
    let started = cognito(
        http,
        Operation::Start,
        json!({
            "AuthFlow": "USER_SRP_AUTH",
            "ClientId": client_id,
            "AuthParameters": params,
        }),
    )
    .await?;
    if started.get("ChallengeName").and_then(Value::as_str) != Some("PASSWORD_VERIFIER") {
        return Err(Error::Api("Cognito asked for an unsupported sign-in step".into()));
    }
    let challenge = string_map(started.get("ChallengeParameters"))?;
    let responses = srp
        .process_challenge(challenge)
        .map_err(|_| Error::Api("could not prepare the Cognito password proof".into()))?;
    let answered =
        cognito(http, Operation::Prove, password_verifier_request(&started, client_id, responses)).await?;
    tokens_from(&answered, None, username, client_id)
}

/// Exchanges a refresh token for a new id token. Cognito may not rotate
/// the refresh token; `previous` is kept when the answer has none.
pub async fn refresh(http: &reqwest::Client, refresh_token: &str, client_id: &str) -> Result<Tokens, Error> {
    let answered = cognito(
        http,
        Operation::Refresh,
        json!({
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "ClientId": client_id,
            "AuthParameters": { "REFRESH_TOKEN": refresh_token },
        }),
    )
    .await?;
    tokens_from(&answered, Some(refresh_token.to_string()), "", client_id)
}

pub(crate) async fn revoke(http: &reqwest::Client, token: &str, client_id: &str) -> Result<(), Error> {
    cognito(http, Operation::Revoke, json!({"Token":token,"ClientId":client_id})).await?;
    Ok(())
}

// A challenge may include a stateful session. Return it unchanged to the
// same Cognito endpoint, as AWS requires, without persisting or logging it.
fn password_verifier_request(started: &Value, client_id: &str, responses: HashMap<String, String>) -> Value {
    let mut request = json!({
        "ChallengeName": "PASSWORD_VERIFIER",
        "ClientId": client_id,
        "ChallengeResponses": responses,
    });
    if let Some(session) = started.get("Session").and_then(Value::as_str) {
        request["Session"] = json!(session);
    }
    request
}

#[derive(Clone, Copy)]
enum Operation {
    Start,
    Prove,
    Refresh,
    Revoke,
}

impl Operation {
    fn target(self) -> &'static str {
        match self {
            Self::Start | Self::Refresh => "AWSCognitoIdentityProviderService.InitiateAuth",
            Self::Prove => "AWSCognitoIdentityProviderService.RespondToAuthChallenge",
            Self::Revoke => "AWSCognitoIdentityProviderService.RevokeToken",
        }
    }

    fn stage(self) -> &'static str {
        match self {
            Self::Start => "starting password sign-in",
            Self::Prove => "verifying the password proof",
            Self::Refresh => "renewing the session",
            Self::Revoke => "revoking the session",
        }
    }
}

// Never relay a raw authentication response (including proxy errors) to the UI.
// The operation is known locally, and only fixed strings are returned.
fn rejection(operation: Operation, value: &Value) -> Error {
    let code = value.get("__type").and_then(Value::as_str).unwrap_or("").rsplit('#').next();
    let reason = match code {
        Some("NotAuthorizedException" | "UserNotFoundException") => match operation {
            Operation::Start => "Sign-in refused. Check your login name and the selected server.",
            Operation::Prove => {
                "Password proof refused. Check your login name and password, and that your computer's date and time are correct."
            }
            Operation::Refresh => {
                "Saved session refused (expired, revoked or invalid). Log in again with your password."
            }
            Operation::Revoke => "Session revocation refused.",
        },
        Some("UserNotConfirmedException") => "Confirm your account on Abstract Play first.",
        Some("PasswordResetRequiredException") => "Reset your password on Abstract Play first.",
        Some("TooManyRequestsException" | "LimitExceededException") => "Too many requests. Try again later.",
        Some("InvalidParameterException") => "Cognito rejected an authentication parameter.",
        Some("ResourceNotFoundException") => "Cognito could not find the configured authentication service.",
        _ => "Cognito could not complete the request.",
    };
    let detail = match (code, value["message"].as_str()) {
        (Some("NotAuthorizedException"), Some("Incorrect username or password.")) => {
            "; credentials or password proof rejected"
        }
        (Some("NotAuthorizedException"), Some("Invalid session for the user, session is expired.")) => {
            "; challenge session expired"
        }
        (Some("NotAuthorizedException"), Some("Invalid session for the user.")) => {
            "; invalid challenge session"
        }
        (Some("NotAuthorizedException"), Some("Refresh Token has expired")) => "; refresh token expired",
        (Some("NotAuthorizedException"), Some("Refresh Token has been revoked")) => "; refresh token revoked",
        _ => "",
    };
    Error::Api(format!("{reason} (Cognito: {}{detail})", operation.stage()))
}

async fn cognito(http: &reqwest::Client, operation: Operation, body: Value) -> Result<Value, Error> {
    let url = format!("https://cognito-idp.{COGNITO_REGION}.amazonaws.com/");
    let response = http
        .post(url)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", operation.target())
        .json(&body)
        .send()
        .await
        .map_err(|e| Error::Network(e.to_string()))?;
    let status = response.status();
    let text = response.text().await.map_err(|e| Error::Network(e.to_string()))?;
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(rejection(operation, &value));
    }
    Ok(value)
}

fn tokens_from(
    value: &Value,
    previous_refresh: Option<String>,
    fallback_name: &str,
    client_id: &str,
) -> Result<Tokens, Error> {
    let result = value
        .get("AuthenticationResult")
        .ok_or_else(|| Error::Api("sign-in did not return a token".into()))?;
    let id_token = result.get("IdToken").and_then(Value::as_str).unwrap_or("").to_string();
    if id_token.is_empty() {
        return Err(Error::Api("sign-in did not return a token".into()));
    }
    let refresh_token =
        result.get("RefreshToken").and_then(Value::as_str).map(str::to_string).or(previous_refresh);
    let claims = payload(&id_token).ok_or_else(invalid_token)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    if claims["token_use"] != "id"
        || claims["aud"] != client_id
        || claims["exp"].as_u64().is_none_or(|exp| exp <= now.as_secs())
        || claims["sub"].as_str().is_none_or(str::is_empty)
    {
        return Err(invalid_token());
    }
    let username = claims["cognito:username"]
        .as_str()
        .or_else(|| claims["name"].as_str())
        .unwrap_or(fallback_name)
        .to_owned();
    let user_id = claims["sub"].as_str().map(str::to_owned);
    Ok(Tokens { id_token, refresh_token, username, user_id })
}

fn invalid_token() -> Error {
    Error::Api("Cognito returned an invalid identity token".into())
}

// These claims only come from direct TLS replies from Cognito. They check
// for mixed-up sessions. AP verifies the signed token on authenticated calls.
fn payload(token: &str) -> Option<Value> {
    let mut parts = token.split('.');
    let header = parts.next()?;
    let data = parts.next()?;
    let signature = parts.next()?;
    if header.is_empty() || signature.is_empty() || parts.next().is_some() {
        return None;
    }
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(data).ok()?).ok()
}

impl Tokens {
    pub(crate) fn check_pool(&self, pool: &str) -> Result<(), Error> {
        let issuer = format!("https://cognito-idp.{COGNITO_REGION}.amazonaws.com/{pool}");
        if payload(&self.id_token).is_some_and(|claims| claims["iss"] == issuer) {
            Ok(())
        } else {
            Err(invalid_token())
        }
    }
}

pub(crate) fn token_expiry(token: &str) -> Option<i64> {
    payload(token)?["exp"].as_i64()
}

fn string_map(value: Option<&Value>) -> Result<HashMap<String, String>, Error> {
    let Some(object) = value.and_then(Value::as_object) else {
        return Err(Error::Api("sign-in challenge had no parameters".into()));
    };
    Ok(object.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refresh_must_match_the_pool_and_app_and_be_unexpired() {
        let fixture = |exp: u64| {
            let claims = json!({"iss":"https://cognito-idp.us-east-1.amazonaws.com/test",
                "aud":"app","token_use":"id","sub":"Ada","exp":exp});
            let data = URL_SAFE_NO_PAD.encode(claims.to_string());
            json!({"AuthenticationResult":{"IdToken": format!("header.{data}.signature")}})
        };
        let value = fixture(4_102_444_800);
        let tokens = tokens_from(&value, Some("old".into()), "", "app").unwrap();
        assert_eq!(tokens.refresh_token.as_deref(), Some("old"));
        assert!(tokens.check_pool("test").is_ok());
        assert!(tokens.check_pool("other").is_err());
        assert!(tokens_from(&value, None, "", "wrong").is_err());
        assert!(tokens_from(&fixture(1), None, "", "app").is_err());
    }

    #[test]
    fn a_password_challenge_preserves_the_optional_session() {
        let make = |started: Value| {
            password_verifier_request(
                &started,
                "test-app",
                HashMap::from([("USERNAME".into(), "Ada".into())]),
            )
        };
        let with = make(json!({"Session":"test-session"}));
        assert_eq!(with["Session"], "test-session");
        assert_eq!(with["ChallengeResponses"]["USERNAME"], "Ada");
        assert_eq!(with["ClientId"], "test-app");
        assert!(make(json!({})).get("Session").is_none());
    }

    #[test]
    fn malformed_tokens_and_auth_errors_never_return_the_input() {
        let response = json!({"__type":"NotAuthorizedException","message":"echoed-secret",
            "AuthenticationResult":{"IdToken":"echoed-secret","RefreshToken":"also-secret"}});
        for operation in [Operation::Start, Operation::Prove, Operation::Refresh, Operation::Revoke] {
            let error = rejection(operation, &response).to_string();
            assert!(!error.contains("secret"));
            assert!(error.contains(operation.stage()));
        }
        assert!(rejection(Operation::Refresh, &response).to_string().contains("Saved session refused"));
        assert!(rejection(Operation::Prove, &response).to_string().contains("Password proof refused"));
        let expired = json!({"__type":"NotAuthorizedException","message":"Invalid session for the user, session is expired."});
        assert!(rejection(Operation::Prove, &expired).to_string().contains("challenge session expired"));
        let Err(err) = tokens_from(&response, None, "Ada", "app") else { panic!("malformed token") };
        assert!(!err.to_string().contains("secret"));
    }
}
