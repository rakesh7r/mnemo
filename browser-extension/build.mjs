import { copyFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const directory = new URL("./", import.meta.url);
for (const filename of ["manifest.json", "popup.html", "popup.css"]) {
  await copyFile(new URL(filename, directory), fileURLToPath(new URL(`build/${filename}`, directory)));
}
