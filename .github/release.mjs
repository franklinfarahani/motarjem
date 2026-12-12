// Run only in the prepare and sign steps. Cargo never receives the signing key.
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";

const mode = process.argv[2];
if (mode === "keygen") {
  if (process.stdout.isTTY) throw Error("Redirect the private key to secure storage");
  const { privateKey } = generateKeyPairSync("ed25519");
  process.stdout.write(privateKey.export({ type: "pkcs8", format: "der" }).toString("base64"));
  process.exitCode = 0;
} else {
  const key = createPrivateKey({
    key: Buffer.from(process.env.MOTARJEM_SIGNING_KEY, "base64"), type: "pkcs8", format: "der",
  });
  if (key.asymmetricKeyType !== "ed25519") throw Error("Expected an Ed25519 signing key");
  const version = readFileSync("Cargo.toml", "utf8").match(/^version = "(\d+\.\d+\.\d+)"\r?$/m)?.[1];
  if (!version || process.env.GITHUB_REF_NAME !== "v" + version) throw Error("Tag must match Cargo.toml");
  const repo = process.env.GITHUB_REPOSITORY;
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo)) throw Error("Expected owner/repo");
  const publicKey = createPublicKey(key).export({ format: "jwk" });
  const bytes = JSON.stringify([...Buffer.from(publicKey.x, "base64url")]);
  if (mode === "prepare") {
    appendFileSync(process.env.GITHUB_ENV, "MOTARJEM_REPOSITORY=" + repo + "\nMOTARJEM_UPDATE_KEY=" + bytes + "\n");
  } else if (mode === "sign") {
    if (process.env.MOTARJEM_UPDATE_KEY !== bytes || process.env.MOTARJEM_REPOSITORY !== repo)
      throw Error("Signing configuration changed during build");
    const exe = readFileSync("dist/Motarjem/Motarjem.exe");
    const payload = JSON.stringify({
      target: "motarjem-windows-x64", version, size: exe.length,
      sha: createHash("sha256").update(exe).digest("hex"),
    });
    const signature = [...sign(null, Buffer.from(payload), key)];
    writeFileSync("dist/update.json", JSON.stringify({ payload, signature }));
  } else {
    throw Error("Use keygen, prepare or sign");
  }
}
