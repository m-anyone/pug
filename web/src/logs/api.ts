import { request } from '../api/client.ts';
import type { HistoryData } from './cycles.ts';

export function readPowerHistory(signal?: AbortSignal) {
  return request<HistoryData>('reboot/history', 'GET', undefined, signal);
}
