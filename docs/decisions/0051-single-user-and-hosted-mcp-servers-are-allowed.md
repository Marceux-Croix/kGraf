# Decision 0051: kGraf stays single-user; hosted MCP servers are allowed

**Status:** Accepted
**Related:** [decision 0005](0005-internal-envelope-and-protocols.md), [decision 0043](0043-one-shared-prefix-many-private-slices.md), [decision 0087](0087-dependencies-fetched-on-the-host-with-consent.md)

## In short

kGraf serves one person on one machine. It has no accounts and no shared servers of its own. A Model Context Protocol (MCP) server is an outside program or service that offers tools to the models. If you add them, kGraf can use MCP servers on your machine and hosted ones on the network.

## Context

Reference MCP client code is often written for services with many users, and carries machinery a single-user desktop program does not need. A strict reading of "nothing leaves the machine" would also refuse hosted MCP servers, although a model provider already receives your code as part of normal work. The point of the network rule is that kGraf operates no network destination and sends nothing you did not configure.

## Decision

1. **Single user.** No separate customer accounts (tenants), per-user access lists, sharing permissions, copies of the service or coordination between separate users. Per-user credential stores, shared catalogs and tenant isolation are out of scope.
2. **Local and hosted MCP servers.** The client speaks stdio to local servers and Streamable HTTP to remote ones. It authenticates to a remote server for the local user and keeps the token on that user's machine.
3. **Outbound network traffic.** Traffic goes to the model providers and the MCP servers you configured, with your own credentials. A project's package registry is also allowed when you permit dependency fetching ([decision 0087](0087-dependencies-fetched-on-the-host-with-consent.md)). kGraf operates no service, sends no telemetry and keeps no account.

## Consequences and limits

- A hosted MCP server receives whatever tool arguments a worker sends it, and that can include code. The screen for adding a remote server says so.
- Every remote MCP call is recorded against the agent and task that made it. It costs no tokens directly, but it is outbound traffic and must be visible to you.
- A change in a remote server's tool list takes effect when the next task starts, never mid-run. That is because tool definitions sit in the text every worker's request starts with ([decision 0043](0043-one-shared-prefix-many-private-slices.md)).
- A second user, a shared deployment or a relay server run by kGraf would each need a new decision.
