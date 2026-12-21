import { useState, type FormEvent } from 'react';
import { Alert, Button, Checkbox, Group, Modal, PasswordInput, Select, Stack, Text, TextInput } from '@mantine/core';
import { AlertTriangle } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { preview, validate } from './form';
import { security } from './format';
import type { Command, Connection, Device, Dialog } from './types';

const options = (['wpa', 'sae', 'open'] as const).map(value => ({ value, label: security[value] }));

export function WifiDialog({ device, target, disabled, pending, error, submit, close }: {
  device: Device;
  target: Dialog;
  disabled: boolean;
  pending: boolean;
  error: unknown;
  submit: (command: Command) => void;
  close: () => void;
}) {
  const point = target.action === 'connect' && target.point;
  const [form, change] = useState<Connection>({
    action: 'connect', hidden: !point, ssid: point ? point.ssid : '',
    security: point && point.security !== 'unsupported' ? point.security : 'wpa',
    password: '', autoConnect: true,
  });
  const [submitted, setSubmitted] = useState(false);
  const errors = submitted ? validate(form, device.backend) : {};
  const { action } = target;
  const { active, name, switching, warning, title, verb } = preview(device, target, form);

  function confirm(event: FormEvent) {
    event.preventDefault();
    if (disabled) return;
    switch (target.action) {
      case 'connect':
        setSubmitted(true);
        if (Object.keys(validate(form, device.backend)).length === 0) submit(form);
        break;
      case 'radio': submit({ action: 'radio', enabled: false }); break;
      case 'disconnect': submit({ action: 'disconnect' }); break;
      default: submit({ action: target.action, id: target.profile.id });
    }
  }

  return (
    <Modal opened centered title={title} onClose={close} closeButtonProps={{ 'aria-label': '关闭', disabled: pending }}>
      <form onSubmit={confirm} noValidate>
        <Stack gap="md">
          <Text size="sm" style={{ overflowWrap: 'anywhere', whiteSpace: 'pre-wrap' }}>
            {action === 'radio' && device.backend === 'networkManager' ?
              '此操作将关闭 NetworkManager 的全局 Wi-Fi 开关, 影响所有无线网卡.' :
              <>{device.name}{switching && <> · 当前连接 <bdi>{active}</bdi></>}
                {name && (action !== 'connect' || !form.hidden) && <>
                  {switching ? ' → ' : ' · '}<strong><bdi>{name}</bdi></strong>
                </>}
              </>}
          </Text>
          {action === 'forget' && <Text size="sm">主机将删除此网络的连接配置和密码.</Text>}
          {action === 'connect' && <>
            {form.hidden && <>
              <TextInput label="网络名称 (SSID)" required withAsterisk={false} value={form.ssid} data-autofocus
                autoComplete="off" autoCapitalize="none" spellCheck={false} disabled={pending} error={errors.ssid}
                onChange={e => change({ ...form, ssid: e.currentTarget.value })} />
              <Select label="安全性" data={options} allowDeselect={false} value={form.security}
                disabled={pending} onChange={value => {
                  const selected = options.find(option => option.value === value);
                  if (selected) change({ ...form, security: selected.value, password: '' });
                }} />
            </>}
            {form.security !== 'open' && (
              <PasswordInput label="Wi-Fi 密码" autoComplete="new-password" required withAsterisk={false}
                visibilityToggleFocusable visibilityToggleButtonProps={{ 'aria-label': '切换密码可见性' }}
                data-autofocus={form.hidden ? undefined : true} value={form.password} error={errors.password}
                disabled={pending} onChange={e => change({ ...form, password: e.currentTarget.value })} />
            )}
            <Checkbox label="自动连接此网络" checked={form.autoConnect} disabled={pending}
              onChange={e => change({ ...form, autoConnect: e.currentTarget.checked })} />
          </>}
          {warning && (
            <Alert color="orange" icon={<AlertTriangle size={18} />}>
              如果你正通过当前 Wi-Fi 访问 Pug, 此操作可能中断连接. 请确保你有其他方式访问主机.
            </Alert>
          )}
          {error != null && <Failure error={error} />}
          <Group justify="end">
            <Button variant="default" onClick={close} disabled={pending} data-autofocus>取消</Button>
            <Button type="submit" loading={pending} disabled={disabled}
              color={action === 'activate' || action === 'connect' ? undefined : 'red.8'}>
              确认{switching ? '切换' : verb}
            </Button>
          </Group>
        </Stack>
      </form>
    </Modal>
  );
}
