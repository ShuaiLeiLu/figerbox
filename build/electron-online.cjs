const { build } = require('../package.json');

// Build the same client into a separate directory so both installers can be tested together.
module.exports = {
  ...build,
  extraResources: [],
  directories: { ...build.directories, output: 'release/online' },
  nsis: {
    ...build.nsis,
    include: 'build/preserve-kernel.nsh',
    artifactName: 'FingerBox-Online-${version}-x64.exe',
  },
};
