import { request } from '../api/client.ts';
import type { AccessPoint, Command, WifiHistory } from './types.ts';

export function scan(name: string) {
  return request<AccessPoint[]>('network/wifi/scan', 'POST', { name }, AbortSignal.timeout(45000));
}

export function apply(name: string, change: Command) {
  return request<void>('network/wifi', 'POST', { name, ...change }, AbortSignal.timeout(120000));
}

export const pageSize = 20;
export function readHistory(page: number, name: string, signal?: AbortSignal) {
  const filter = name ? `&name=${encodeURIComponent(name)}` : '';
  return request<WifiHistory>(`network/history?page=${page}${filter}`, 'GET', undefined, signal);
}
