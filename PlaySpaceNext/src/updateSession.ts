type Payload = {action:'check'} | {action:'install'; version:string; confirmed:true};
type Release = {version:string; notes?:string | null};
export type UpdateReply = {configured?:boolean; available?:boolean; release?:Release | null; started?:boolean};
export type UpdateState =
  | {phase:'idle' | 'checking' | 'current' | 'unconfigured' | 'checkError'}
  | {phase:'available' | 'installing' | 'cancelled' | 'installError'; release:Release};

// The native updater retains exactly one pending release and consumes it on install.
// All UI entry points must therefore use the same check and the same installation lock.
export class UpdateSession {
  private state:UpdateState = {phase:'idle'};
  private active = false;
  private retry?:ReturnType<typeof setTimeout>;

  constructor(
    private readonly send:(payload:Payload, background:boolean)=>Promise<UpdateReply>,
    private readonly onChange:(next:UpdateState)=>void,
  ) {}

  private set(next:UpdateState) {
    this.state = next;
    this.onChange(next);
  }

  start() {
    this.active = true;
    return this.check('startup');
  }

  stop() {
    this.active = false;
    clearTimeout(this.retry);
  }

  reconnect() {
    if (this.state.phase === 'checkError') return this.check('retry');
  }

  async check(source:'manual'|'startup'|'retry'='manual') {
    if (!this.active || this.state.phase === 'checking' || this.state.phase === 'installing') return;
    clearTimeout(this.retry);
    this.set({phase:'checking'});
    try {
      const result = await this.send({action:'check'}, source !== 'manual');
      if (result.configured === false) this.set({phase:'unconfigured'});
      else if (result.available === false) this.set({phase:'current'});
      else if (result.available === true && result.release?.version) {
        this.set({phase:'available', release:result.release});
      } else throw Error('missing update metadata');
    } catch {
      this.set({phase:'checkError'});
      if (source === 'startup' && this.active) this.retry = setTimeout(()=>void this.reconnect(), 30_000);
    }
  }

  async install(version:string) {
    if (!this.active || this.state.phase !== 'available' || version !== this.state.release.version) return;
    const {release} = this.state;
    this.set({phase:'installing', release});
    try {
      const result = await this.send({action:'install', version, confirmed:true}, false);
      if (!result.started) throw Error('installer not started');
      // On success the native app exits and the installer relaunches it.
    } catch (error) {
      this.set({phase:(error instanceof Error ? error.message : error) === 'Cancelled'
        ? 'cancelled' : 'installError', release});
    }
  }
}
