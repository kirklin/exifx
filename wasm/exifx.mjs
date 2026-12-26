// SPDX-License-Identifier: GPL-3.0-or-later
// Runs exifx.wasm, which is in the same directory, with Node.js: node exifx.mjs [OPTIONS] FILE...
// It can only use files in the current directory.
import { existsSync } from "node:fs"
import { readFile } from "node:fs/promises"
import { WASI } from "node:wasi"

const zones = "/usr/share/zoneinfo" // (without these files, times are shown in UTC)
const wasi = new WASI({
  version: "preview1",
  args: ["exifx", ...process.argv.slice(2)],
  env: { TZ: Intl.DateTimeFormat().resolvedOptions().timeZone, ...process.env },
  preopens: { ".": ".", ...(existsSync(zones) && { [zones]: zones }) },
})
const program = await WebAssembly.compile(await readFile(new URL("exifx.wasm", import.meta.url)))
process.exitCode = wasi.start(await WebAssembly.instantiate(program, wasi.getImportObject()))
