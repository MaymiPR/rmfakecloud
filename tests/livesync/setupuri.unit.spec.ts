// Cross-check helper (not part of the library): makes setup URIs with LiveSync's own encoder, both kinds.
import { test, vi } from "vitest";
import { encodeTimeBoundSetupURI } from "@lib/API/processSetting.ts";
import { writeFileSync } from "node:fs";

const env = (k: string, d = "") => process.env[k] ?? d;
test("setup URIs", async () => {
    const at = Number(env("XC_NOW", String(Date.now())));
    vi.useFakeTimers();
    vi.setSystemTime(at);
    const settings = {
        couchDB_URI: "https://notes.example.com", couchDB_USER: "obsidian", couchDB_PASSWORD: "CHANGE_ME",
        couchDB_DBNAME: "vault", encrypt: true, passphrase: "vault-pass", usePathObfuscation: true, E2EEAlgorithm: "v2",
    } as never;
    const pass = env("XC_PASSPHRASE", "uri-pass");
    const timeLimited = await encodeTimeBoundSetupURI(settings, pass, { mode: "ephemeral" });
    const compatible = await encodeTimeBoundSetupURI(settings, pass, { mode: "persistent" });
    vi.useRealTimers();
    writeFileSync(env("XC_OUT"), JSON.stringify({ now: at, passphrase: pass, timeLimited: timeLimited.uri, compatible: compatible.uri }));
});
