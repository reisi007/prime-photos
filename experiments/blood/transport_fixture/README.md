# Backup provider boundary (experimental, no network)

The Rust application's documented login and upload flows were reconstructed
from the original desktop client's protocol, and earlier real-account
acceptance is recorded in `docs/features/LIVE_ACCEPTANCE.md`. That evidence is
not a public, supported third-party Amazon Photos API contract. In particular,
`docs/features/login.md` and `docs/features/upload.md` describe private client
registration and session-based upload flows. The Blood experiment deliberately
does not port those flows, interact with account credentials, or connect to a
real Photos service.

Official Amazon documentation describes supported desktop folder backup and
user-directed manual upload:

- [Desktop automatic backup](https://digprjsurvey.amazon.co.uk/csad/help/node/GMXWPGJQT2UCNCM8)
- [Manual uploads](https://digprjsurvey.amazon.co.uk/csad/help/node/GYXQJHRDJAFS7HF4)
- [Login with Amazon](https://developer.amazon.com/docs/login-with-amazon/authorization-code-grant.html)
- [Amazon Data Portability](https://developer.amazon.com/docs/amazon-data-portability/overview.html)

The latter two document public authorization and data import from Amazon, not
an Amazon Photos upload grant. No public supported Photos backup API could be
verified. Amazon's [Photos terms](https://digprjsurvey.amazon.com/csad/help/node/G201376540)
restrict the service to personal, non-commercial use; check terms applicable to
the actual account and intended usage before choosing a supported provider.

## What the tests establish

The fixture's only actual TLS traffic is an authenticated in-memory exchange
using the existing official AWS-LC-backed layers. It now verifies both request
and reply byte integrity over negotiated HTTP/1.1 using synthetic material.
The HTTP-shaped literals are fixture bytes only; they do not define or implement
a production upload protocol, public endpoint, or general HTTP parser. No
socket, credentials, real account, photo contents or external authority are
used. The generic Blood provider interfaces must remain separate from any
future concrete authorized adapter.

The official Blood 0.0.30 `http` package requires broader package capabilities
including `.Net` even when only using its no-socket test stub. This experiment
leaves these capabilities absent instead of adding them simply for a test.
Blood's pre-alpha AWS-LC wrappers are not themselves audited; generic crypto/TLS
composition does not certify production credential handling.

## Supported next steps

1. Continue native Blood local planning, durable queue and desktop features.
   Once an approved, documented Photos backup API and authorization scope are
   available, implement the narrowly scoped provider behind the journal service,
   with a platform credential store, TLS validation, actual provider receipt
   reconciliation, and independent review. Do not equate admission with remote
   completion, or blindly retry an uncertain upload.
2. A user can choose the folder in Amazon's official desktop backup app. Treat
   this as an external handoff: the Blood UI cannot state a remote upload
   succeeded without authoritative evidence. No implicit app launch, folder
   changes or credentials are required by the experiment.
3. Keep the existing Rust app unchanged as a separate fallback during evaluation.
   The experiment does not call its legacy network implementation or expose its
   sessions, tokens or local account configuration. Assess any future supported
   integration separately; do not make a bridge that silently invokes it.

A full native replacement remains blocked on a supported Photos provider,
secure platform credentials, actual native OS/background integration and
end-to-end verification with authorized test infrastructure.
