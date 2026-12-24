// The whole way from an empty program to a finished campaign, in the real window.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { App } from "./app.mjs";
import { startSmtp } from "./smtp.mjs";

const data = mkdtempSync(join(tmpdir(), "mes-e2e-"));
const smtp = await startSmtp({ delay: 100 });
const step = (text) => console.log(`✓ ${text}`);
let app = await App.start(data);

try {
  await app.click(`(//nav/ul[last()]//button)[last()]`);
  await app.choose("language", "zh");
  await app.see("语言");
  step("switches the language");

  await app.click(`(//nav/ul[last()]//button)[1]`);
  await app.see("还没有发件账号");
  await app.button("添加账号");
  await app.screenshot("account-form");
  await app.fill("address", "me@example.com");
  await app.fill("from-name", "张三");
  await app.fill("password", "wrong");
  await app.fill("host", "localhost");
  await app.fill("port", String(smtp.port));
  await app.button("保存");
  await app.button("测试登录");
  await app.see("无法与邮件服务器建立安全连接", 30_000);
  step("does not accept a server without encryption");
  await app.button("编辑");
  await app.choose("security", "none");
  await app.button("保存");
  await app.button("测试登录");
  await app.see("邮件服务器拒绝了用户名或密码");
  step("reports a wrong password");
  await app.screenshot("accounts");
  await app.button("编辑");
  await app.fill("password", "secret");
  await app.button("保存");
  await app.button("测试登录");
  await app.see("登录成功");
  step("logs in with the right one");

  await app.button("新建任务");
  await app.see("还没有收件人");
  await app.screenshot("recipients-empty");
  await app.fill("name", "新年问候");
  await app.button("粘贴地址");
  await app.fill("paste", "Ann Lee <ann@example.com>\nbad@example.com\nnot an address\nann@example.com");
  await app.button("添加");
  await app.see("1 个地址无效");
  await app.screenshot("import-result");
  await app.button("关闭");
  await app.see("ann@example.com");
  step("adds pasted recipients and reports the invalid one");

  // Leaving at once must not lose what was just typed.
  const typeAndLeave = `const name = document.getElementById("name");
    name.value = arguments[0];
    name.dispatchEvent(new Event("input", { bubbles: true }));
    document.querySelector("nav ul:last-child li:last-child button").click();`;
  await app.run(typeAndLeave, "新年问候 2");
  await app.see("新年问候 2");
  await app.click(`//nav//button[contains(., "新年问候 2")]`);
  await app.find(`//*[@id="name"]`);
  await app.run(typeAndLeave, "新年问候");
  await app.until("the old name to go", async () => !(await app.text()).includes("新年问候 2"));
  step("saves the last change when the page is left");

  // A native file dialog cannot be driven, so what follows it is called directly.
  const [{ id }] = await app.invoke("campaigns");
  await app.invoke("import_recipients", { id, paths: [resolve("examples/recipients.csv"), resolve("examples/recipients.json")] });
  await app.invoke("open_message", { id, path: resolve("examples/message.eml") });

  await app.click(`//nav//button[contains(., "新年问候")]`); // reads it again
  await app.click(`//button[@id="tab-message"]`);
  await app.see("春季活动邀请");
  await app.fill("subject", "你好 ");
  await app.click(`//button[normalize-space()="姓名"]`);
  await app.see("你好 Ann Lee");
  step("fills in the name in the preview");
  await app.screenshot("message");

  await app.click(`//button[@id="tab-send"]`);
  await app.see("开始发送给 6 人");
  await app.fill("test-to", "me@example.com");
  await app.button("发送测试");
  await app.see("测试邮件已发到 me@example.com");
  assert.deepEqual(smtp.mails.splice(0).map((m) => m.to), [["me@example.com"]]);
  step("sends a test");
  await app.screenshot("send");

  await app.button("开始发送给 6 人");
  await app.see("现在发送给 6 人？");
  await app.screenshot("confirm");
  await app.button("发送");
  await app.button("暂停");
  await app.see("你暂停了发送");
  const before = smtp.mails.length;
  assert.ok(before >= 1 && before < 4, `${before} were sent before the pause`);
  await app.screenshot("paused");
  step("pauses in the middle");

  await app.stop();
  app = await App.start(data);
  await app.see("新年问候");
  await app.see("你暂停了发送");
  step("remembers everything after a restart");
  // Without a system keychain, as in CI, the password has to be entered again.
  await app.until("the checks", async () => /发送前检查(?!\s*正在检查)/.test(await app.text()));
  if (!(await app.text()).includes("没有密码")) step("kept the password in the system keychain");
  else {
    await app.click(`(//nav/ul[last()]//button)[1]`);
    await app.button("编辑");
    await app.fill("password", "secret");
    await app.button("保存");
    await app.click(`//nav//button[contains(., "新年问候")]`);
  }
  await app.click(`//button[contains(., "继续发送给剩余")]`);
  await app.button("发送");
  await app.see("已完成", 20_000);
  await app.see("重新发送失败的 1 位");
  const received = smtp.mails.map((m) => m.to.join()).sort();
  assert.deepEqual(received, ["ann@example.com", "jane.smith@example.com", "john.doe@example.com", "li.lei@example.com", "mark.wilson@example.com"]);
  await app.screenshot("done");
  step("finishes, each recipient once, with the bad address marked as failed");

  await app.click(`//button[contains(., "失败") and contains(@class, "count")]`);
  await app.see("no such user");
  await app.screenshot("recipients-failed");
  step("shows why it failed");

  await app.click(`(//nav/ul[last()]//button)[2]`);
  await app.fill("add", "gone@example.com");
  await app.button("添加");
  await app.see("共 1 个地址");
  await app.screenshot("suppressions");
  step("keeps a do-not-contact list");
} catch (e) {
  await app.screenshot("failure").catch(() => {});
  console.error(e.message);
  process.exitCode = 1;
} finally {
  await app.stop();
  smtp.close();
  rmSync(data, { recursive: true, force: true });
}
