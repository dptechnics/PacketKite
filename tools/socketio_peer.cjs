// Optional interoperability peer. Resolve Socket.IO from the operator's NODE_PATH.
const { Server } = require("socket.io");
const http = require("node:http").createServer();
const assert = require("node:assert/strict");
const io = new Server(http, {
  transports: ["websocket"], serveClient: false, pingInterval: 200, pingTimeout: 2000
});
setTimeout(() => process.exit(1), 8000).unref();
io.of("/chat").on("connection", (socket) => {
  let received = false;
  socket.once("message", (payload, ack) => {
    assert.deepEqual(payload, Buffer.from([0, 255]));
    ack("received");
    received = true;
  });
  socket.conn.on("packet", ({type}) => {
    if (received && type === "pong") {
      console.log("ok");
      io.close();
    }
  });
});
http.listen(0, "127.0.0.1", () => console.log(http.address().port));
