import { expect, test, vi } from 'vitest';
import { createTriggerChannel } from '../trigger-channel';

test('delivers a pending menu click once, to the matching subscription only', () => {
  const channel = createTriggerChannel();
  const first = vi.fn(),
    other = vi.fn();
  channel.trigger('a');
  channel.subscribe('b', other);
  const stop = channel.subscribe('a', first);
  expect(first).toHaveBeenCalledTimes(1);
  channel.trigger('a');
  stop();
  channel.trigger('a');
  expect(first).toHaveBeenCalledTimes(2);
  expect(other).not.toHaveBeenCalled();
});

test('a faulty plugin listener cannot interrupt the account menu or another listener', () => {
  const channel = createTriggerChannel();
  const broken = vi.fn(() => { throw Error('fixture'); });
  const healthy = vi.fn();
  channel.subscribe('a', broken);
  channel.subscribe('a', healthy);
  channel.trigger('a');
  channel.trigger('a');
  expect(broken).toHaveBeenCalledTimes(1);
  expect(healthy).toHaveBeenCalledTimes(2);
});
