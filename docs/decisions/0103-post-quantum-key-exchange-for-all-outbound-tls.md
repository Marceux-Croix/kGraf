# Decision 0103: Outbound connections are protected against future quantum computers

**Status:** Accepted
**Related:** [decision 0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md), [decision 0055](0055-reuse-existing-code-before-writing-new-code.md), [decision 0087](0087-dependencies-fetched-on-the-host-with-consent.md), [decision 0090](0090-google-adapters.md)

## In short

Data recorded today could be decrypted years from now by a large quantum computer. kGraf's outgoing connections therefore ask first for a key exchange that combines a classical and a quantum-resistant method ("post-quantum hybrid"). Your data stays private if either one holds. Some servers do not support it, and kGraf warns you about them.

Words used on this page:

- A **route** is one way to reach a model: a vendor, a request format and an address.

## Context

Requests to model providers carry your prompts and code, which stay sensitive for years.

## Decision

- **One TLS configuration** (rustls on aws-lc-rs) for every HTTP client: providers, decision client, MCP clients, update check. A client built without it cannot connect.
- **TLS 1.3 only**, one cipher suite (`TLS13_AES_256_GCM_SHA384`), groups in order `X25519MLKEM768`, `secp384r1`, `X25519`. `X25519` remains for servers that pick neither of the others (the measured Bedrock endpoint in us-east-1 does).
- **The server chooses.** A server with no post-quantum support gets a classical group and is not refused. A server without TLS 1.3 cannot be reached.
- **Checked at run start.** kGraf makes one handshake, with no request, to each `https` host of the run's routes, without delaying the run. A classical group, missing TLS 1.3 or no common suite is a `Warning:`; no answer within 5 seconds says the host was not checked. It never fails a run.
- **Trust.** Providers and updates use a built-in Mozilla root set; MCP uses your system's trust store.
- **Update signing**, when built, will use ML-DSA-87 and Ed25519 together, both verified. It is not built.

## Why

kGraf builds every client's TLS settings in one place, and a test for each client checks what it sends. That is harder to get wrong than a program-wide default, which a missed call would silently skip.

## Options rejected

- A program-wide default encryption library.
- Upgrading the HTTP library alone: it does not put ML-KEM, the post-quantum part, first.
- Offering only the hybrid: it refuses hosts measured to answer classically.
- Offering pure ML-KEM-1024: it drops the classical half, and the measured hosts do not need it.

## Consequences and limits

- These are outside this decision: package managers that download through the egress proxy, and git or SSH. So is Google's sign-in library for Vertex, which still offers TLS 1.2 and more suites (hybrid first).
- AWS request signing stays HMAC-SHA-256. FIPS mode is not offered.
