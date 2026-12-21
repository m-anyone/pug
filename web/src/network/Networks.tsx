import { Button, Group, Tabs } from '@mantine/core';
import { useMutation } from '@tanstack/react-query';
import { LockKeyhole, Plus, RefreshCw, Wifi, WifiHigh, WifiLow } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { scan } from './api';
import { enableAutoConnect } from './form';
import { describe } from './format';
import type { AccessPoint, Command, Device, Dialog } from './types';
import styles from './wifi.module.css';

function Signal({ point }: { point: AccessPoint }) {
  const { signal } = point;
  const Icon = signal === null || signal >= 70 ? Wifi : signal >= 40 ? WifiHigh : WifiLow;
  return <Icon size={19} className={styles.muted} />;
}

export function Networks({ device, disabled, submit, ask }: {
  device: Device;
  disabled: boolean;
  submit: (command: Command) => void;
  ask: (dialog: Dialog) => void;
}) {
  const { current, name, saved } = device;
  // Only a user's explicit scan triggers radio activity.
  const search = useMutation({ mutationFn: () => scan(name) });
  const points = search.data ?? [];
  return (
    <Tabs defaultValue={device.enabled ? 'nearby' : 'saved'} className={styles.networks}>
      <Tabs.List>
        <Tabs.Tab value="nearby" disabled={!device.enabled}>附近的网络</Tabs.Tab>
        <Tabs.Tab value="saved">已保存 ({saved.length})</Tabs.Tab>
      </Tabs.List>
      <Tabs.Panel value="nearby">
        <Group justify="space-between" gap="xs" mt="md">
          <Button variant="default" size="xs" leftSection={<RefreshCw size={14} />}
            disabled={disabled} loading={search.isPending} onClick={() => search.mutate()}>
            {search.data ? '重新扫描' : '扫描 Wi-Fi'}
          </Button>
          <Button variant="subtle" size="compact-sm" leftSection={<Plus size={15} />}
            disabled={disabled || search.isPending} onClick={() => ask({ action: 'connect' })}>连接隐藏网络</Button>
        </Group>
        {search.error && <Failure error={search.error} />}
        {search.isPending && <p className={styles.hint} role="status">正在扫描附近的网络...</p>}
        {search.data && !points.length && <p className={styles.hint} role="status">附近暂无可用网络.</p>}
        {points.length > 0 && (
          <ul className={styles.list}>
            {points.map(point => {
              const { ssid, security } = point;
              const active = current?.ssid === ssid && current.security === security;
              const profiles = saved.filter(p => p.ssid === ssid);
              return (
                <li key={security + ':' + ssid}>
                  <Signal point={point} />
                  <div className={styles.text}>
                    <strong><bdi>{ssid}</bdi></strong>
                    <p className={styles.muted}>
                      {security !== 'open' && <LockKeyhole size={12} />} {describe(point)}
                    </p>
                  </div>
                  {active ? <span className={styles.active}>已连接</span> :
                    profiles.length > 1 ? <span className={styles.muted}>请从已保存网络中选择</span> :
                    !profiles.length && security === 'unsupported' ? <span className={styles.muted}>需主机配置</span> : (
                      <Button size="xs" variant="light" disabled={disabled} aria-label={`连接 ${ssid}`}
                        onClick={() => ask(profiles.length ? { action: 'activate', profile: profiles[0] } :
                          { action: 'connect', point })}>连接</Button>
                    )}
                </li>
              );
            })}
          </ul>
        )}
      </Tabs.Panel>
      <Tabs.Panel value="saved">
        {saved.length ? (
          <ul className={styles.list}>
            {saved.map(profile => {
              const enable = enableAutoConnect(profile, device.backend);
              return (
                <li key={profile.id} className={styles.saved}>
                  <div className={styles.text}>
                    <Group gap="xs">
                      <strong><bdi>{profile.ssid}</bdi></strong>
                      {profile.active && <span className={styles.active}>已连接</span>}
                    </Group>
                    <p className={styles.muted}>系统自动连接{profile.autoConnect ? '已开启' : '已关闭'}</p>
                  </div>
                  <Group gap="sm">
                    {enable && (
                      <Button size="xs" variant="default" aria-label={`为 ${profile.ssid} 开启自动连接`}
                        disabled={disabled} onClick={() => submit(enable)}>开启自动连接</Button>
                    )}
                    {device.enabled && !profile.active && (
                      <Button size="xs" variant="light" aria-label={`连接 ${profile.ssid}`}
                        disabled={disabled} onClick={() => ask({ action: 'activate', profile })}>连接</Button>
                    )}
                    <Button variant="subtle" size="compact-sm" color="red.8" aria-label={`忘记 ${profile.ssid}`}
                      disabled={disabled} onClick={() => ask({ action: 'forget', profile })}>忘记</Button>
                  </Group>
                </li>
              );
            })}
          </ul>
        ) : <p className={styles.hint}>暂无已保存的网络.</p>}
      </Tabs.Panel>
    </Tabs>
  );
}
