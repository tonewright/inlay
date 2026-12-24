const validator = require('gltf-validator');
const fs = require('node:fs');
const path = require('node:path');
async function check() {
  for (const name of ['source.glb', 'morph.glb', 'edited.glb']) {
    const bytes = fs.readFileSync(path.join(process.argv[2], name));
    const { issues } = await validator.validateBytes(new Uint8Array(bytes), { uri: name });
    console.log(name, issues.numErrors, 'errors,', issues.numWarnings, 'warnings');
    if (issues.numErrors || issues.numWarnings) {
      console.error(issues.messages);
      process.exitCode = 1;
    }
  }
}
check().catch(e => { console.error(e); process.exitCode = 1; });
