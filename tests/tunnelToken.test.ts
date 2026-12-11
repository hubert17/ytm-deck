import test from 'node:test';
import assert from 'node:assert/strict';
import { extractCloudflareTunnelToken } from '../src/utils/tunnelToken.ts';

test('extractCloudflareTunnelToken extracts eyJ tokens from CLI commands and raw strings', () => {
  const token = 'eyJhIjoiMTIzNDU2Nzg5MCIsInQiOiJhYmNkZWZnaGlqa2xtbm9wIn0=';
  const fromCmd = extractCloudflareTunnelToken(`cloudflared.exe service install ${token}`);
  assert.ok(fromCmd);
  assert.equal(fromCmd.token, token);
  assert.equal(fromCmd.extractedFromCommand, true);

  const raw = extractCloudflareTunnelToken(token);
  assert.ok(raw);
  assert.equal(raw.token, token);
  assert.equal(raw.extractedFromCommand, false);
});
