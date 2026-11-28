// A stand-in for the gateway, for the start-up check: it refuses every request
// the way the real one refuses a wrong key. Nothing leaves the computer.
import { createServer } from "node:http";

const port = Number(process.argv[2] ?? 8089);
createServer((request, response) => {
  request.resume();
  response.writeHead(401, { "content-type": "application/json" });
  response.end(JSON.stringify({ error: { message: "Invalid API key", type: "authentication_error" } }));
}).listen(port, "127.0.0.1", () => console.log(`fake gateway on ${port}`));
