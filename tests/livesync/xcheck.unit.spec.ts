// Cross-check helper (not part of the library): writes or reads a vault with LiveSync's own code.
import { test } from "vitest";
import { DirectFileManipulator } from "@lib/API/DirectFileManipulatorV2.ts";
import { writeFileSync, readFileSync } from "node:fs";

const env = (k: string, d = "") => process.env[k] ?? d;
test("xcheck", async () => {
    const dfm = new DirectFileManipulator({
        url: env("XC_URL", "http://127.0.0.1:5984"), username: env("XC_USER", "admin"), password: env("XC_PASS", "admin"),
        database: env("XC_DB", "vault"), passphrase: env("XC_PASSPHRASE") || undefined,
        obfuscatePassphrase: env("XC_OBFUSCATE") || undefined, E2EEAlgorithm: "v2",
        handleFilenameCaseSensitive: env("XC_CASE") === "1", customChunkSize: 60,
    } as never);
    await dfm.ready.promise;
    const mode = env("XC_MODE");
    if (mode === "write") {
        const files = JSON.parse(readFileSync(env("XC_IN"), "utf8")) as Record<string, string>;
        for (const [path, text] of Object.entries(files)) {
            const now = Date.now();
            if (path.endsWith(".bin")) {
                const bytes = Buffer.from(text, "base64");
                await dfm.put(path, new Blob([bytes]), { ctime: now, mtime: now, size: bytes.length }, "newnote");
            } else {
                await dfm.put(path, [text], { ctime: now, mtime: now, size: text.length }, "plain");
            }
        }
    } else if (mode === "read") {
        const paths = JSON.parse(readFileSync(env("XC_IN"), "utf8")) as string[];
        const out: Record<string, unknown> = {};
        for (const p of paths) {
            const e = await dfm.get(p as never);
            if (!e) { out[p] = null; continue; }
            const data = (e as any).data as string[];
            out[p] = p.endsWith(".bin") ? Buffer.from(data.join(""), "base64").toString("base64") : data.join("");
            out[p + ":deleted"] = !!(e as any).deleted;
        }
        writeFileSync(env("XC_OUT"), JSON.stringify(out));
    } else if (mode === "delete") {
        const paths = JSON.parse(readFileSync(env("XC_IN"), "utf8")) as string[];
        for (const p of paths) await dfm.delete(p);
    }
    await dfm.close();
}, 120000);
