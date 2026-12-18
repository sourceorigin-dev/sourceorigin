# Native and command-line apps

Sign users in to a desktop app or a command-line tool with the system browser.
Origin Auth sends the user back to your app either on a loopback port it listens
on, or through a URL scheme your app owns, as RFC 8252 describes.

## Before you start

1. [Register](register-an-app.md) an app, answering **No, it runs in the
   browser or on a device** to **Does your app have a backend that can keep a
   secret?**. A native app can't keep a secret: anyone can read it from the
   app.
2. Choose how users come back to your app, and add that redirect URI:
   - **A loopback port**, for a command-line tool or a desktop app that can
     listen on a local port, such as `http://127.0.0.1/callback`.
   - **A private-use scheme**, for an app the operating system opens by its
     own URL scheme, such as `com.example.notes:/callback`.

The `auth-service client create` command and the admin dashboard register these
redirect URIs too, for an app without a backend.

## Come back on a loopback port

Register the callback without a port, such as `http://127.0.0.1/callback` or
`http://[::1]/callback`, not with a fixed one: Origin Auth lets a remembered
consent send a code to a port registered exactly, which any app on the device
can listen on while yours isn't running. Then:

1. Listen on a port the operating system picks, on the loopback address you
   registered, such as `127.0.0.1:0`.
2. Send the authorization request with that port in its `redirect_uri`, such as
   `http://127.0.0.1:51004/callback`.
3. Open the authorization URL in the system browser.
4. On the callback, exchange the code, sending the same `redirect_uri`, port
   included.

For an app without a backend, Origin Auth matches a loopback redirect URI on
any port. The scheme, address, path and query still match exactly.

With the Rust SDK, make the client once you know the port:

```rust
let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
let port = listener.local_addr()?.port();
let client = issuer.client(ClientConfig {
    client_id: "c_…".parse()?,
    credentials: Credentials::None,
    redirect_uri: format!("http://127.0.0.1:{port}/callback").parse()?,
});
let (url, pending) = client.authorize(&AuthorizeRequest::default()).await?;
```

The pending login remembers the redirect URI, so `client.complete` sends the
same one with the code. The TypeScript SDK works the same way with the
`redirectUri` you give `issuer.client`.

## Come back through your app's own scheme

Name the scheme after a domain you control, reversed, such as
`com.example.notes` for `notes.example.com`. Write the redirect URI with a
single slash after the colon: `com.example.notes:/callback`.

1. Register the scheme with the operating system, so it opens your app.
2. Send the authorization request with that redirect URI.
3. When the operating system hands your app the URL, exchange its code with the
   same redirect URI.

A private-use scheme matches exactly, and only an app without a backend may
register one, as a redirect URI or a post-logout URI.

## Check that it works

1. Start the sign-in from your app. The system browser opens Origin Auth.
2. Sign in. The consent screen names your app. It asks at every sign-in, not
   only the first, when your app listens on a port it didn't register, or on
   port 80, or uses its own scheme: any app on the device could do the same, so
   Origin Auth doesn't let a remembered answer send it a code (RFC 8252 §8.6).
3. Select **Continue**. Origin Auth shows **Return to the application**, since a
   page can't redirect a form to a loopback address or another scheme.
4. Select **Continue**. Your app receives the code.

## Troubleshooting

- **The console refuses the URI with "must use https".** A private-use scheme
  must be a reverse domain name, such as `com.example.notes`, with no `//`
  after the colon. A loopback redirect URI uses an IP address, not
  `localhost`.
- **The console refuses the URI because it "uses a native app's own scheme".**
  Only an app without a backend may register a private-use scheme.
- **Auth answers `redirect_uri is not registered for this client`.** Check the
  path and query: only a loopback port may differ from the registered URI.
- **The token endpoint answers `redirect_uri must match the one sent with the
  authorization request`.** Send the redirect URI from the authorization
  request, port included, with the code.
