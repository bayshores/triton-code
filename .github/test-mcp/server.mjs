#!/usr/bin/env node
// A stand-in MCP server for the checks. It speaks MCP over stdin and stdout
// and offers one tool, "roll". The checks start it with npx, the way a person
// adds an MCP server from npm, to see that this works on every system.
import { createInterface } from "node:readline";

const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");
const tools = [{ name: "roll", description: "Roll a die and return the number it shows.", inputSchema: { type: "object", properties: {} } }];

createInterface({ input: process.stdin }).on("line", (line) => {
  const message = JSON.parse(line);
  const answer = (result) => send({ jsonrpc: "2.0", id: message.id, result });
  if (message.method === "initialize") {
    answer({ protocolVersion: message.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "triton-test-mcp", version: "1.0.0" } });
  } else if (message.method === "tools/list") {
    answer({ tools });
  } else if (message.method === "tools/call") {
    answer({ content: [{ type: "text", text: "The die shows 4." }] });
  } else if (message.id !== undefined) {
    answer({});
  }
});
