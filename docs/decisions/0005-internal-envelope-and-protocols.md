# Decision 0005: kGraf uses one message format inside, based on Anthropic's, and no network protocol between agents

**Status:** Accepted

**Related:** [0001](0001-native-agent-loop.md), [0006](0006-provider-layer-shape.md), [0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md), [0067](0067-every-agent-is-an-addressable-session.md)

## In short

Inside kGraf, all messages use the shape of Anthropic's Messages API. Other providers (companies or local servers that run models) are converted to and from it. All agents run in one program, so they need no network protocol to talk to each other. kGraf uses the Model Context Protocol (MCP), a standard for offering tools to models, only to call outside tools.

## Context

**Why that shape.** Anthropic, Moonshot Kimi, DeepSeek, Qwen and OpenRouter all offer it, and Kimi mirrors its usage fields. For them it is the actual wire format. OpenAI and Google do not, and need adapters.

**Why reasoning cannot be converted.** A model's hidden reasoning (its "thinking") has a different shape and ID scheme at each provider, so converting it loses an identifier. The provider then rejects the reasoning when it is sent back. Anthropic thinking blocks are also tied to the exact system prompt, tools and earlier messages: change any byte and the API returns an error. Switching models mid-conversation silently drops them.

**Why no agent protocol.** Agents are tasks in one Rust process and can share data directly. Agent2Agent (A2A, a protocol for agents to call each other) would add serialization, a web address scheme and authentication for threats that cannot occur. Its Rust library is also young. No standard for agents inside one process was found.

## Decision

- kGraf has its own message types, shaped like the Anthropic Messages API.
- Reasoning content is **never converted**. It stays with the turn, tagged by provider, and is replayed only to the same provider and model, or not at all.
- Agent-to-agent messages use kGraf's own types. Their vocabulary (task, message, parts, artifact, capability; A2A's eight task states) matches A2A, so a bridge later would only need serialization. kGraf runs no HTTP server.
- **MCP** is used as a client only. Local tool servers run over standard input and output; hosted ones are allowed ([0051](0051-single-user-and-hosted-mcp-servers-are-allowed.md)).

## Why

MCP as a tool client needs no port or authentication for local servers. MCP's direction is also moving away from agent-to-agent use: sampling, roots and logging are deprecated.

## Options rejected

- **A2A as the internal protocol.** Solves a problem kGraf does not have, with a young library.
- **MCP for agent-to-agent.** The specification is narrowing away from it.
- **AGNTCY and ACP.** Little use; ACP merged into A2A.
- **One converted reasoning shape.** Loses identifiers, so reasoning can no longer be sent back.

## Consequences and limits

- A worker's thinking blocks are never given to a worker on a different model.
- Transcripts are append-only. Editing an earlier message invalidates everything after it, so shrinking context must not rewrite history ([0057](0057-compaction-never-rewrites-and-runs-re-ground-on-the-original-instruction.md)).
- Both tool-call ID fields are kept. The parts of a message stay in order. An unknown block type is passed through byte for byte.
- **Revisit** an A2A bridge when a process outside kGraf first needs to address a kGraf worker.
