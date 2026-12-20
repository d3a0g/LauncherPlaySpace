import {afterEach, describe, expect, it, vi} from 'vitest';
import {UpdateSession, type UpdateReply} from './updateSession';

const next = {configured:true, available:true, release:{version:'2.4.2', notes:'Changes'}};
const current = {configured:true, available:false};
function fixture() {
  const send = vi.fn<(payload:unknown, background:boolean)=>Promise<UpdateReply>>();
  const changed = vi.fn();
  const updates = new UpdateSession(send,changed);
  const state = ()=>changed.mock.lastCall?.[0];
  return {updates,send,state};
}

afterEach(()=>vi.useRealTimers());
describe('signed application update session', ()=>{
  it('checks automatically once and keeps a late result available without installing',async()=>{
    vi.useFakeTimers();
    const {updates,send,state} = fixture();
    send.mockImplementation(()=>new Promise(resolve=>setTimeout(()=>resolve(next),12_000)));
    const pending = updates.start();
    await updates.start();
    await updates.check();
    await vi.advanceTimersByTimeAsync(11_999);
    expect(state()).toEqual({phase:'checking'});
    await vi.advanceTimersByTimeAsync(1);
    await pending;
    await vi.advanceTimersByTimeAsync(600_000);
    expect(send.mock.calls).toEqual([[{action:'check'},true]]);
    expect(state()).toEqual({phase:'available',release:next.release});
    updates.stop();
  });
  it('makes a single delayed retry on a failed startup request',async()=>{
    vi.useFakeTimers();
    const {updates,send,state} = fixture();
    send.mockRejectedValue(new Error('timeout'));
    await updates.start();
    expect(state().phase).toBe('checkError');
    await vi.advanceTimersByTimeAsync(29_999);
    expect(send).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(90_000);
    expect(send).toHaveBeenCalledTimes(2);
    expect(state().phase).toBe('checkError');
    send.mockResolvedValue(next);
    await updates.reconnect();
    expect(state().phase).toBe('available');
    await updates.reconnect();
    expect(send).toHaveBeenCalledTimes(3);
    expect(send.mock.calls.every(([,background])=>background)).toBe(true);
  });
  it('does not contact the channel while offline and cancels pending retries',async()=>{
    vi.useFakeTimers();
    const {updates,send,state} = fixture();
    send.mockRejectedValueOnce('offline').mockResolvedValue(current);
    await updates.check();
    expect(send).not.toHaveBeenCalled();
    await updates.start();
    updates.stop();
    await updates.reconnect();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(send).toHaveBeenCalledTimes(1);
    await updates.start();
    expect(state().phase).toBe('current');
  });
  it('does not advertise a new version on an empty, malformed or disabled feed',async()=>{
    const {updates,send,state} = fixture();
    send.mockResolvedValueOnce({configured:false}).mockResolvedValueOnce({available:true}).mockResolvedValueOnce(current);
    await updates.start();
    expect(state().phase).toBe('unconfigured');
    await updates.check();
    expect(state().phase).toBe('checkError');
    await updates.check();
    expect(state().phase).toBe('current');
    await updates.install(next.release.version);
    expect(send).toHaveBeenCalledTimes(3);
  });
  it('requires the selected version, locks out concurrent checks and rechecks after cancellation',async()=>{
    const {updates,send,state} = fixture();
    send.mockResolvedValueOnce(next).mockRejectedValueOnce('Cancelled').mockResolvedValueOnce(next)
      .mockRejectedValueOnce('download failed');
    await updates.start();
    await updates.install('2.4.3');
    expect(send).toHaveBeenCalledTimes(1);
    await Promise.all([updates.install('2.4.2'),updates.install('2.4.2'),updates.check()]);
    expect(send).toHaveBeenLastCalledWith({action:'install',version:'2.4.2',confirmed:true},false);
    expect(state().phase).toBe('cancelled');
    await updates.install('2.4.2');
    expect(send).toHaveBeenCalledTimes(2);
    await updates.check();
    expect(send).toHaveBeenLastCalledWith({action:'check'}, false);
    await updates.install('2.4.2');
    expect(send).toHaveBeenCalledTimes(4);
    expect(state().phase).toBe('installError');
  });
});
