import assert from 'node:assert/strict';
import test from 'node:test';
import { matchWalls } from '../../tools/parity/run_parity.mjs';

const segment = x => [[x, 0], [x, 50]];

test('wall matching accepts reversed endpoints and includes exactly 1px', () => {
  const rust = [segment(0)];
  const ref = [[[0.5, 51], [1, 1]]];
  assert.deepEqual(matchWalls(rust, ref), {
    matched: 1, maxError: 1, unmatched: [], rustUnmatched: [],
  });
});

test('a difference beyond 1px and missing or extra walls remain unmatched', () => {
  const wrong = segment(1.000001);
  const missing = segment(100);
  const extra = segment(200);
  const result = matchWalls([segment(0), segment(50), extra], [wrong, segment(50), missing]);
  assert.equal(result.matched, 1);
  assert.deepEqual(result.unmatched, [wrong, missing]);
  assert.deepEqual(result.rustUnmatched, [segment(0), extra]);
  assert.deepEqual(matchWalls([segment(0)], [segment(0), segment(0)]).unmatched, [segment(0)]);
});

test('overlapping candidates get a one-to-one assignment', () => {
  const result = matchWalls([segment(0), segment(1)], [segment(0.2), segment(-0.8)]);
  assert.equal(result.matched, 2);
  assert.deepEqual(result.unmatched, []);
  assert.deepEqual(result.rustUnmatched, []);
});
