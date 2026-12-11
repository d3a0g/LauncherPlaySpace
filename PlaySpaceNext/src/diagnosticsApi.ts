import {request} from './api';

export const performanceRequest = <T>(action: string, input: Record<string, unknown> = {}) =>
  request<T>('performance', {action, ...input});
export const doctorRequest = <T>(action: string, input: Record<string, unknown> = {}) =>
  request<T>('doctor', {action, ...input});

export type OptionalNumber = number | null | undefined;
export type Hardware = {
  cpu: string; physicalCores: number | null; logicalCores: number; cpuMhz: number | null;
  ramBytes: number; board: string | null; windows: string; directxMajor: number | null;
  gpus: Gpu[];
  displays: {name: string; width: number; height: number; hertz: number | null; primary: boolean}[];
};
export type Gpu = {key: string; name: string; vendor: number; device: number; dedicatedBytes: number;
  sharedBytes: number; driver: string | null; featureLevel: string | null};
export type GpuPoint = {key: string; busy: number | null; temp: number | null; vramBytes?: number | null};
export type GpuSample = GpuPoint & {dedicatedBytes: number | null; sharedBytes: number | null;
  warningTemp: number | null; hotspot: number | null; mhz: number | null; memoryMhz: number | null;
  fanRpm: number | null; powerPercent: number | null; watts: number | null};
export type Inventory = {hardware: Hardware; volumes: {drive: string; kind: string; filesystem: string;
  freeBytes: number; totalBytes: number}[]};
export type Sample = {at: number; cpu: number | null; cores: number[]; cpuMhz: number | null;
  cpuTemp: number | null; cpuWatts: number | null; ramBytes: number | null; availableBytes: number | null;
  diskPercent: number | null; readBps: number | null; writeBps: number | null; rxBps: number | null;
  txBps: number | null; uptime: number; gpus: GpuSample[]};
export type Point = {at: number; cpu: number | null; ramBytes: number | null; cpuTemp: number | null;
  gpus: GpuPoint[]; disk: number | null; readBps: number | null; writeBps: number | null;
  rxBps: number | null; txBps: number | null};
export type Active = {id: string; gameId: string; gameName: string; kind: 'session' | 'benchmark';
  state: string; elapsed: number; remaining: number | null; frames: string;
  fps: number | null; frameMs: number | null};
export type Notice = {id: string; kind: string; at: string; gameName: string | null};
export type LiveData = {latest: Sample | null; points: Point[]; active: Active[]; notices: Notice[]; running?: {id: string}[]};
export type Settings = {
  schema: number; monitoring: boolean; recordSessions: boolean; fps: boolean; temperatures: boolean; externalSensors: boolean;
  disks: boolean; sensorSeconds: number; graphSeconds: number; retentionDays: number; storageMb: number;
  heatNotices: boolean; launchNotices: boolean; unavailable: 'continue' | 'explain';
};
export type SettingsView = {settings: Settings; settingsError: boolean; provider: string; providerVersion: string};
type Summary = {average: number | null; max: number | null; count: number};
export type FramePoint = {second: number; meanMs: number; maxMs: number};
export type Frame = {count: number; meanMs: number; averageFps: number; medianFps: number; minFps: number;
  maxFps: number; low1: number | null; low01: number | null; p95Ms: number; p99Ms: number;
  spikes: number; measuredSeconds: number; generatedFrames: number; frameTypeAvailable: boolean;
  syncInterval: number | null; points: FramePoint[]};
export type Session = {id: string; gameId: string; gameName: string; startedAt: string; seconds: number;
  status: string; kind: string; scene: string; targetFps: number | null; launchProfile: string;
  graphics: Record<string, string | boolean | number>; hardware: Hardware; method: string;
  frameState: string; frame: Frame | null; totals: {samples: number; cpu: Summary; cpuTemp: Summary;
  busiestCore: Summary; ram: Summary; ramFree: Summary;
  gpus: {key: string; busy: Summary; dedicated: Summary; temp: Summary; warningTemp: number | null; hotCount: number}[]}};
export type SessionList = {sessions: Session[]; skipped: number; total: number};
export type Delta = {a: number; b: number; difference: number; percent: number | null} | null;
export type Comparison = {a: Session; b: Session; warnings: string[]; fps: Delta; low1: Delta;
  p99: Delta; ram: Delta; gpuTemp: Delta; vram: Delta};
export type Rule = {key: string; confidence: string; observed: number; reference: number | null; unit: string; action: string};
export type Finding = {key: string; status: string; source: string; confidence: string; action: string;
  risk: string; undo: string; detail: string; number: number | null; unit: string};
export type Report = {id: string; gameId: string; gameName: string; startedAt: string; mode: string;
  state: string; stage: string; progress: number; findings: Finding[]};
export type DoctorHistory = {reports: Report[]; skipped: number};
export type FixPlan = {review: string; fix: string; risk: string; undo: string; change: Record<string, string | number>};

export const gib = (n: OptionalNumber) => n == null ? null : n / 1073741824;
export const mib = (n: OptionalNumber) => n == null ? null : n / 1048576;
export const primaryGpu = (session: Session) => session.hardware.gpus.length === 1
  ? session.totals.gpus.find(gpu => gpu.key === session.hardware.gpus[0].key) : undefined;
