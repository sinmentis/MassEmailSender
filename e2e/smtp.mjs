import { createServer } from "node:net";

/** A mail server for tests: accepts everything except addresses that start with `bad`. */
export function startSmtp({ delay = 0 } = {}) {
  const mails = [];
  const server = createServer((socket) => {
    let buffer = "";
    let data = null;
    let to = [];
    const say = (line) => socket.writable && socket.write(`${line}\r\n`);
    socket.on("error", () => {});
    say("220 test");
    socket.on("data", async (chunk) => {
      buffer += chunk.toString("utf8");
      for (let end; (end = buffer.indexOf("\r\n")) >= 0; ) {
        const line = buffer.slice(0, end);
        buffer = buffer.slice(end + 2);
        if (data !== null) {
          if (line !== ".") {
            data.push(line);
            continue;
          }
          mails.push({ to, data: data.join("\r\n") });
          data = null;
          to = [];
          await new Promise((r) => setTimeout(r, delay));
          say("250 ok");
        } else if (/^EHLO/i.test(line)) say("250-test\r\n250 AUTH PLAIN");
        else if (/^AUTH/i.test(line)) say(Buffer.from(line.split(" ")[2], "base64").toString().endsWith("\0secret") ? "235 ok" : "535 5.7.8 bad credentials");
        else if (/^RCPT TO:<bad/i.test(line)) say("550 5.1.1 no such user");
        else if (/^RCPT TO:/i.test(line)) {
          to.push(line.slice(9, -1));
          say("250 ok");
        } else if (/^DATA/i.test(line)) {
          data = [];
          say("354 go");
        } else if (/^QUIT/i.test(line)) {
          say("221 bye");
          socket.end();
        } else say("250 ok");
      }
    });
  });
  return new Promise((resolve) =>
    server.listen(0, "127.0.0.1", () => resolve({ port: server.address().port, mails, close: () => server.close() })),
  );
}
