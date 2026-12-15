// Regenerates tests/fixtures/database-scripts.json from the TypeScript source, which the Rust
// test database_engines::scripts_match_the_typescript_output compares byte for byte.
//   LXC_HOSTING_SOURCE=/path/to/lxc-hosting bun scripts/dump-database-scripts.ts > tests/fixtures/database-scripts.json
const root = process.env.LXC_HOSTING_SOURCE || new URL("../../../lxc-hosting", import.meta.url).pathname;
const e = await import(`${root}/src/lib/server/database-engines.ts`);
const engines = ["postgresql", "mariadb", "mongodb", "redis", "sqlite"] as const;
const ctx = { database: "shop_db", user: "shop_user", password: "Pw23abcDEF", ramMb: 512, version: "19" };
const out: Record<string, string> = {};
for (const engine of engines) {
  out[`install:${engine}`] = e.installScript(engine, ctx);
  out[`install-small:${engine}`] = e.installScript(engine, { ...ctx, ramMb: 100, version: null });
  out[`reset:${engine}`] = e.resetPasswordScript(engine, ctx, "OldPw12345");
  out[`backup:${engine}`] = e.backupScript(engine, ctx);
  out[`restore:${engine}`] = e.restoreScript(engine, ctx);
  out[`tls-reload:${engine}`] = e.tlsReloadScript(engine);
  out[`connection:${engine}`] = e.connectionString(engine, { ...ctx, password: "p@ss w/rd" }, "db.kmerhosting.com", 12100);
}
out["sqld-key"] = e.sqldKeyScript("-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA\n-----END PUBLIC KEY-----\n");
console.log(JSON.stringify(out, null, 1));
