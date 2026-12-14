use chirpstack_api::tonic::{Request, Status};
use uuid::Uuid;

use crate::config;

pub mod claims;
pub mod error;
pub mod validator;

#[derive(PartialEq, Eq, Debug, Clone)]
pub enum AuthID {
    None,
    User(Uuid),
    Key(Uuid),
}

pub fn auth_interceptor(mut req: Request<()>) -> Result<Request<()>, Status> {
    let conf = config::get();

    let auth_str = match req.metadata().get("authorization") {
        Some(v) => match v.to_str() {
            Ok(vv) => Some(vv),
            Err(e) => {
                return Err(Status::unauthenticated(format!("{}", e)));
            }
        },
        None => None,
    };

    let auth_id = auth_id_from_header(auth_str, conf.api.secret.as_ref())?;
    req.extensions_mut().insert(auth_id);

    Ok(req)
}

/// Returns the AuthID for the given authorization header value.
///
/// A missing header returns AuthID::None, as some API methods do not require authorization.
/// Each method performs its own authorization.
pub fn auth_id_from_header(auth_str: Option<&str>, secret: &[u8]) -> Result<AuthID, Status> {
    let auth_str = match auth_str {
        Some(v) => v,
        None => {
            return Ok(AuthID::None);
        }
    };

    let auth_str = match auth_str.strip_prefix("Bearer ") {
        Some(v) => v,
        None => {
            return Err(Status::unauthenticated(
                "authorization metadata must be in format 'Bearer <TOKEN>",
            ));
        }
    };

    let token = match claims::AuthClaim::decode(auth_str, secret) {
        Ok(v) => v,
        Err(e) => {
            return Err(Status::unauthenticated(format!("{}", e)));
        }
    };

    let id = match Uuid::parse_str(&token.sub) {
        Ok(v) => v,
        Err(e) => {
            return Err(Status::unauthenticated(format!("{}", e)));
        }
    };

    match token.typ.as_ref() {
        "user" => Ok(AuthID::User(id)),
        "key" => Ok(AuthID::Key(id)),
        _ => Err(Status::unauthenticated(format!(
            "invalid token typ: {}",
            token.typ
        ))),
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use chrono::{Duration, Utc};

    const SECRET: &[u8] = b"test-secret";

    fn token(claim: &claims::AuthClaim, secret: &[u8]) -> String {
        format!("Bearer {}", claim.encode(secret).unwrap())
    }

    #[test]
    fn test_auth_id_from_header() {
        let user_id = Uuid::new_v4();
        let key_id = Uuid::new_v4();

        // No header: unauthenticated request, each handler decides.
        assert_eq!(AuthID::None, auth_id_from_header(None, SECRET).unwrap());

        // Valid user and API key tokens.
        let user_tok = token(&claims::AuthClaim::new_for_user(&user_id), SECRET);
        assert_eq!(
            AuthID::User(user_id),
            auth_id_from_header(Some(&user_tok), SECRET).unwrap()
        );
        let key_tok = token(&claims::AuthClaim::new_for_api_key(&key_id), SECRET);
        assert_eq!(
            AuthID::Key(key_id),
            auth_id_from_header(Some(&key_tok), SECRET).unwrap()
        );

        // Missing "Bearer " prefix.
        let raw = claims::AuthClaim::new_for_api_key(&key_id)
            .encode(SECRET)
            .unwrap();
        assert!(auth_id_from_header(Some(&raw), SECRET).is_err());

        // Signed with a different secret.
        let other = token(&claims::AuthClaim::new_for_api_key(&key_id), b"other");
        assert!(auth_id_from_header(Some(&other), SECRET).is_err());

        // Expired user token.
        let mut expired = claims::AuthClaim::new_for_user(&user_id);
        expired.exp = Some((Utc::now() - Duration::try_days(1).unwrap()).timestamp() as usize);
        assert!(auth_id_from_header(Some(&token(&expired, SECRET)), SECRET).is_err());

        // Unknown token type.
        let mut unknown = claims::AuthClaim::new_for_api_key(&key_id);
        unknown.typ = "service".into();
        assert!(auth_id_from_header(Some(&token(&unknown, SECRET)), SECRET).is_err());

        // Subject is not a UUID.
        let mut bad_sub = claims::AuthClaim::new_for_api_key(&key_id);
        bad_sub.sub = "not-a-uuid".into();
        assert!(auth_id_from_header(Some(&token(&bad_sub, SECRET)), SECRET).is_err());
    }
}
