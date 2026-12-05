# Episodic MCP

Remote MCP server for Episodic. It exposes the domain API as structured tools
over stateless Streamable HTTP at `/prod/mcp` and authenticates users with the
same Google identity as the Episodic web app.

## Shared backend revision

`episodic-services` and `shared` are pinned to backend revision
`7717c2f15cc0b0347ff9f7844b651531b3161e8d` in `Cargo.toml` and `Cargo.lock`.
The backend source is fetched from Git; the sibling backend checkout is not
needed to build this repository.

## Build

```sh
./scripts/build.sh
```

The script creates `target/lambda/episodic-mcp.zip` for the Terraform module in
`episodic-app-infra-cloud`.

## Google login

An unauthenticated MCP request returns an OAuth resource metadata challenge.
Compatible clients discover the authorization server, dynamically register,
open the existing Google sign-in page, and return to their registered callback
with a short-lived authorization code. The client exchanges it with PKCE for
an access token and refresh token. No bearer token is displayed or copied.

The existing Vercel app serves OAuth metadata at its root, avoiding the
`/prod` discovery limitation of API Gateway's execute-api URL. The API Gateway
URL remains the protected resource. This adds no custom domain, Google client
secret, Gmail permission, extra fixed-cost AWS resource, or third-party
identity provider.

Access tokens last 15 minutes and refresh tokens last 30 days. MCP clients
refresh access automatically; when the refresh token expires, the user signs
in again through the same browser flow.

## Related repos

- [episodic-app-web](https://github.com/maxsonferovante/episodic-app-web) — web app and Google OAuth sign-in
- [episodic-app-backend](https://github.com/maxsonferovante/episodic-app-backend) — shared Rust services and Episodic API
- [episodic-app-infra-cloud](https://github.com/maxsonferovante/episodic-app-infra-cloud) — AWS infrastructure (Terraform)

## License

MIT. See [LICENSE](LICENSE).
