// Gives the Rust crates the version in package.json, which `changeset version` sets.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';

const { version } = JSON.parse(fs.readFileSync('package.json', 'utf8'));
const cargo = fs.readFileSync('Cargo.toml', 'utf8');
fs.writeFileSync('Cargo.toml', cargo.replace(/^version = ".*"$/m, `version = "${version}"`));
execFileSync('cargo', ['update', '--workspace', '--offline'], { stdio: 'inherit' });
