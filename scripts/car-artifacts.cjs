// Copy public recipe artifacts into one portable acceptance directory.
const fs = require('node:fs');
const path = require('node:path');
const root = process.env.SPLENDOR_DATA_DIR || '.splendor-data/car';
const dir = process.argv[2] || 'artifacts/car';
const report = JSON.parse(fs.readFileSync(path.join(dir, 'build-report.json'), 'utf8'));
for (const item of report.exports) {
  const source = path.join(root, item.artifact.relative_path);
  fs.copyFileSync(source, path.join(dir, path.basename(source)));
}
