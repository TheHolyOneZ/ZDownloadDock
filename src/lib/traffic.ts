import { create } from 'zustand';
import type { Flow, LaneFlow, Traffic } from './bindings';

export const HISTORY = 121;
export const SAMPLE_SECONDS = 0.5;
const TRAIL = 28;
export const LANE_TRAIL = 60;

interface TrafficState {
  speed: number;
  up: number;
  connections: number;
  flows: ReadonlyMap<number, Flow>;
  trails: ReadonlyMap<number, readonly number[]>;
  history: readonly number[];
  lanes: ReadonlyMap<string, LaneFlow>;
  laneTrail: readonly ReadonlyMap<string, number>[];
}

export const useTraffic = create<TrafficState>(() => ({
  speed: 0,
  up: 0,
  connections: 0,
  flows: new Map(),
  trails: new Map(),
  history: Array.from({ length: HISTORY }, () => 0),
  lanes: new Map(),
  laneTrail: Array.from({ length: LANE_TRAIL }, () => new Map()),
}));

export function recordTraffic(traffic: Traffic): void {
  useTraffic.setState((state) => ({
    speed: traffic.speed,
    up: traffic.up,
    connections: traffic.flows.reduce((sum, flow) => sum + flow.connections, 0),
    flows: new Map(traffic.flows.map((flow) => [flow.id, flow])),
    trails: new Map(
      traffic.flows.map((flow) => [
        flow.id,
        [...(state.trails.get(flow.id) ?? []), flow.speed].slice(-TRAIL),
      ]),
    ),
    history: [...state.history.slice(1), traffic.speed],
    lanes: new Map(traffic.lanes.map((lane) => [lane.key, lane])),
    laneTrail: [
      ...state.laneTrail.slice(1),
      new Map(traffic.lanes.map((lane) => [lane.key, lane.speed])),
    ],
  }));
}
