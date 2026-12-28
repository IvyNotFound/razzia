// Vérifie un fichier comme le fera razzia : signature, version signée. Même format que minisign.
//   node verifier-signature.mjs <clé publique> <fichier> <signature> <version>
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

const [key, file, signature, version] = process.argv.slice(2);
const refuse = (why) => {
  console.error(`refusé : ${why}`);
  process.exit(1);
};
const lines = (path) => Buffer.from(readFileSync(path, "utf8").trim(), "base64").toString("utf8").trimEnd().split("\n");

const publicBytes = Buffer.from(lines(key)[1] ?? "", "base64");
const [, packed, comment = "", global] = lines(signature);
const signed = Buffer.from(packed ?? "", "base64");
if (publicBytes.length !== 42 || signed.length !== 74) refuse("format inconnu");
// « ED » : le contenu est haché avant d'être signé. Tauri ne signe pas autrement.
if (signed.toString("latin1", 0, 2) !== "ED") refuse("algorithme inconnu");
if (!publicBytes.subarray(2, 10).equals(signed.subarray(2, 10))) refuse("signé par une autre clé");

const x = publicBytes.subarray(10).toString("base64url");
const ed25519 = createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x }, format: "jwk" });
const hash = createHash("blake2b512").update(readFileSync(file)).digest();
if (!verify(null, hash, ed25519, signed.subarray(10))) refuse("fichier différent de celui qui a été signé");
const trusted = comment.replace(/^trusted comment: /, "");
const bound = Buffer.concat([signed.subarray(10), Buffer.from(trusted)]);
if (!verify(null, bound, ed25519, Buffer.from(global ?? "", "base64"))) refuse("commentaire modifié");
if (!trusted.split("\t").includes(`version:${version}`)) refuse(`signé pour une autre version que ${version}`);
console.log(`ok : signé pour la version ${version}`);
