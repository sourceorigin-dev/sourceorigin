//! The fixture user's claims, as auth signs them.

use super::{CLIENT, ISSUER, NONCE, RESOURCE, USER, Vectors, at};
use sourceorigin_common::{
    AuthenticationMethod, ClientId, DeliveryId, SessionId, TokenId,
    protocol::claims::{
        Absent, AccessTokenClaims, Acr, Audience, AuthenticationClaims, IdTokenClaims,
        LogoutEvents, LogoutTokenClaims, ProfileClaims,
    },
};

impl Vectors {
    /// Claims of the access token auth issues for the fixture user.
    pub(super) fn access_claims() -> AccessTokenClaims {
        AccessTokenClaims {
            iss: ISSUER.into(),
            sub: USER.into(),
            aud: Audience::One(RESOURCE.into()),
            client_id: CLIENT.parse::<ClientId>().expect("client ID"),
            jti: "01936f3e-8c00-7000-8000-000000000003"
                .parse::<TokenId>()
                .expect("token ID"),
            scope: "openid profile notes:read".parse().expect("scopes"),
            iat: at(-60),
            exp: at(240),
            nbf: None,
            authentication: Self::authentication(),
            act: None,
            cnf: None,
            profile: Self::profile(),
            extra: (),
        }
    }

    /// Claims of the ID token issued with [`Self::access_claims`].
    pub(super) fn id_claims() -> IdTokenClaims {
        IdTokenClaims {
            iss: ISSUER.into(),
            sub: USER.into(),
            aud: Audience::One(CLIENT.into()),
            azp: None,
            iat: at(-60),
            exp: at(240),
            nbf: None,
            nonce: Some(NONCE.into()),
            authentication: Self::authentication(),
            profile: Self::profile(),
        }
    }

    /// Claims of the logout token auth sends when the fixture session ends, signed
    /// 10 seconds before [`NOW`](super::NOW).
    pub(super) fn logout_claims() -> LogoutTokenClaims {
        LogoutTokenClaims {
            iss: ISSUER.into(),
            aud: Audience::One(CLIENT.into()),
            iat: at(-10),
            exp: at(110),
            jti: "01936f3e-8c00-7000-8000-000000000006"
                .parse::<DeliveryId>()
                .expect("delivery ID"),
            sub: Some(USER.into()),
            sid: Self::authentication().sid,
            events: LogoutEvents,
            nonce: Absent,
        }
    }

    /// The fixture session, signed in by passkey an hour ago.
    fn authentication() -> AuthenticationClaims {
        AuthenticationClaims {
            sid: Some(
                "01936f3e-8c00-7000-8000-000000000002"
                    .parse::<SessionId>()
                    .expect("session ID"),
            ),
            auth_time: Some(at(-3600)),
            amr: AuthenticationMethod::Passkey.amr().into(),
            acr: Some(Acr::PhishingResistant),
        }
    }

    /// The fixture user's profile claims.
    fn profile() -> ProfileClaims {
        ProfileClaims {
            preferred_username: Some("ada".into()),
            name: Some("Ada Lovelace".into()),
            picture: Some(format!(
                "{ISSUER}/pictures/0199a000-0000-7000-8000-000000000001"
            )),
            profile_version: Some(1),
            ..ProfileClaims::default()
        }
    }
}
