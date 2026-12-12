<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { encode as encodeQr } from 'uqr';
import { Check, Copy, Download, Globe, KeyRound, Play, Square, X } from '@lucide/vue';
import Dialog from '@/components/ui/Dialog.vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import {
  useWebServerStore,
  type TunnelMode,
  type TunnelProtocol,
} from '@/stores/webServerStore.ts';
import { getPluginAccessToken, setPluginAccessToken } from '@/services/platform.ts';
import { copyTextToClipboard } from '@/utils/clipboard.ts';
import { extractCloudflareTunnelToken } from '@/utils/tunnelToken.ts';
import { useTransientKey } from '@/utils/useTransientFlag.ts';

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  (e: 'update:open', value: boolean): void;
}>();

const webStore = useWebServerStore();

const port = ref(48220);
const bindMode = ref<'localhost' | 'lan'>('localhost');
const requirePasscode = ref(true);
const tunnelMode = ref<TunnelMode>('external');
const tunnelProtocol = ref<TunnelProtocol>('auto');
const autoStartTunnel = ref(true);
const publicTunnelUrl = ref('');
const tunnelTokenInput = ref('');
const pluginTokenInput = ref('');
const savingPluginToken = ref(false);
const { activeKey: copiedKey, trigger: triggerCopiedKey } = useTransientKey(1500);

watch(
  () => props.open,
  async (isOpen) => {
    if (isOpen) {
      await webStore.refresh();
      if (webStore.status) {
        port.value = webStore.status.port;
        bindMode.value = webStore.status.bindMode === 'lan' ? 'lan' : 'localhost';
        requirePasscode.value = webStore.status.requirePasscode;
      }
      tunnelMode.value = webStore.tunnelConfig.mode;
      tunnelProtocol.value = webStore.tunnelConfig.protocol;
      autoStartTunnel.value = webStore.tunnelConfig.autoStartTunnel;
      publicTunnelUrl.value = webStore.tunnelConfig.publicTunnelUrl;
      pluginTokenInput.value = await getPluginAccessToken();
    }
  }
);

const shareUrl = computed(() => {
  const st = webStore.status;
  if (!st?.running) return '';
  return st.effectiveTunnelUrl || st.lanUrl || st.localUrl || '';
});

const pluginExampleUrl = computed(() => {
  const base = (shareUrl.value || 'https://ytm-deck.example.com').replace(/\/+$/, '');
  const tok = pluginTokenInput.value.trim();
  const suffix = tok ? `&token=${encodeURIComponent(tok)}` : '';
  return `${base}/?client=poordooytify&username=hubert17&theme=dark${suffix}`;
});

function generatePluginToken() {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  pluginTokenInput.value = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

async function savePluginToken(clear = false) {
  savingPluginToken.value = true;
  webStore.error = null;
  try {
    const val = clear ? null : pluginTokenInput.value.trim() || null;
    await setPluginAccessToken(val);
    if (clear) pluginTokenInput.value = '';
    await webStore.refresh();
  } catch (e) {
    webStore.error = e instanceof Error ? e.message : String(e);
  } finally {
    savingPluginToken.value = false;
  }
}

const qrData = computed(() => {
  if (!props.open || !shareUrl.value) return null;
  try {
    const encoded = encodeQr(shareUrl.value, { border: 1, ecc: 'M' });
    const parts: string[] = [];
    for (let y = 0; y < encoded.size; y += 1) {
      for (let x = 0; x < encoded.size; x += 1) {
        if (encoded.data[y]?.[x]) {
          parts.push(`M${x},${y}h1v1h-1z`);
        }
      }
    }
    return { size: encoded.size, path: parts.join('') };
  } catch {
    return null;
  }
});

async function copyValue(key: string, val: string) {
  try {
    await copyTextToClipboard(val);
    triggerCopiedKey(key);
  } catch (e) {
    webStore.error = e instanceof Error ? e.message : String(e);
  }
}

async function saveTunnel() {
  let tokenToSave: string | null = null;
  if (tunnelTokenInput.value.trim()) {
    const extracted = extractCloudflareTunnelToken(tunnelTokenInput.value);
    tokenToSave = extracted ? extracted.token : tunnelTokenInput.value.trim();
  }
  await webStore.updateTunnelConfig({
    mode: tunnelMode.value,
    protocol: tunnelProtocol.value,
    autoStartTunnel: autoStartTunnel.value,
    publicTunnelUrl: publicTunnelUrl.value.trim(),
    tunnelToken: tokenToSave,
  });
  tunnelTokenInput.value = '';
}

async function toggleServer() {
  if (webStore.status?.running) {
    await webStore.stopServer();
  } else {
    await webStore.startServer({
      port: Number(port.value) || 48220,
      bindMode: bindMode.value,
      requirePasscode: requirePasscode.value,
    });
  }
}
</script>

<template>
  <Dialog :open="open" title="Web Host & Cloudflare Tunnel" @update:open="emit('update:open', $event)">
    <div class="space-y-5 text-sm">
      <!-- Web Server Controls -->
      <div class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/40 p-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 font-semibold">
            <Globe class="h-4 w-4 text-[var(--primary)]" />
            Embedded Axum Server
          </div>
          <Badge :tone="webStore.status?.running ? 'success' : 'neutral'">
            {{ webStore.status?.running ? `Running on :${webStore.status.port}` : 'Stopped' }}
          </Badge>
        </div>

        <div class="grid gap-3 sm:grid-cols-3">
          <div class="space-y-1">
            <label class="text-xs text-[var(--muted-foreground)]">Port</label>
            <input
              v-model.number="port"
              type="number"
              class="w-full rounded-lg border border-[var(--input)] bg-[var(--background)] px-3 py-1.5 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            />
          </div>
          <div class="space-y-1">
            <label class="text-xs text-[var(--muted-foreground)]">Bind Mode</label>
            <select
              v-model="bindMode"
              class="w-full rounded-lg border border-[var(--input)] bg-[var(--background)] px-3 py-1.5 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            >
              <option value="localhost">Localhost only (127.0.0.1)</option>
              <option value="lan">LAN (0.0.0.0)</option>
            </select>
          </div>
          <div class="flex items-end pb-1">
            <label class="inline-flex items-center gap-2 text-xs cursor-pointer">
              <input v-model="requirePasscode" type="checkbox" class="h-4 w-4 accent-[var(--primary)]" />
              <span>Require Passcode</span>
            </label>
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3 pt-1">
          <div
            v-if="webStore.status?.requirePasscode && webStore.status.passcode"
            class="flex flex-wrap items-center gap-2 text-xs"
          >
            <span class="text-[var(--muted-foreground)]">Passcode:</span>
            <code class="rounded bg-[var(--background)] px-2 py-0.5 font-mono font-bold select-text">
              {{ webStore.status.passcode }}
            </code>
            <Button
              variant="outline"
              size="sm"
              class="h-7 px-2 text-xs"
              aria-label="Copy passcode"
              @click="copyValue('passcode', webStore.status.passcode)"
            >
              <Check v-if="copiedKey === 'passcode'" class="h-3.5 w-3.5 text-emerald-500" />
              <Copy v-else class="h-3.5 w-3.5" />
              {{ copiedKey === 'passcode' ? 'Copied!' : 'Copy' }}
            </Button>
          </div>
          <Button
            :variant="webStore.status?.running ? 'danger' : 'primary'"
            size="sm"
            :disabled="webStore.loading"
            @click="toggleServer"
          >
            <Square v-if="webStore.status?.running" class="h-3.5 w-3.5" />
            <Play v-else class="h-3.5 w-3.5" />
            {{ webStore.status?.running ? 'Stop Web Host' : 'Start Web Host' }}
          </Button>
        </div>

        <!-- Share URL + QR -->
        <div
          v-if="webStore.status?.running && shareUrl"
          class="flex flex-col items-start gap-3 sm:flex-row sm:items-center sm:justify-between sm:gap-4 rounded-xl border border-[var(--border)] bg-[var(--background)] p-3"
        >
          <div class="w-full min-w-0 space-y-1">
            <div class="text-[11px] uppercase tracking-wider text-[var(--muted-foreground)]">
              Active URL
            </div>
            <div class="font-mono text-xs truncate select-text">{{ shareUrl }}</div>
            <Button variant="outline" size="sm" @click="copyValue('url', shareUrl)">
              <Check v-if="copiedKey === 'url'" class="h-3.5 w-3.5 text-emerald-500" />
              <Copy v-else class="h-3.5 w-3.5" />
              {{ copiedKey === 'url' ? 'Copied!' : 'Copy URL' }}
            </Button>
          </div>
          <div v-if="qrData" class="shrink-0 rounded-lg bg-white p-1.5 border border-[var(--border)]">
            <svg :viewBox="`0 0 ${qrData.size} ${qrData.size}`" class="h-20 w-20 text-slate-900">
              <rect width="100%" height="100%" fill="white" />
              <path :d="qrData.path" fill="currentColor" />
            </svg>
          </div>
        </div>
      </div>

      <!-- Cloudflare Tunnel Sidecar -->
      <div class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/40 p-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="font-semibold">
            Cloudflare Tunnel (<code class="font-mono text-xs">cloudflared</code>)
          </div>
          <Badge :tone="webStore.status?.tunnel.status === 'connected' ? 'success' : 'neutral'">
            {{ webStore.status?.tunnel.status || 'disabled' }}
          </Badge>
        </div>

        <div class="grid gap-3 sm:grid-cols-2">
          <div class="space-y-1">
            <label class="text-xs text-[var(--muted-foreground)]">Tunnel Mode</label>
            <select
              v-model="tunnelMode"
              class="w-full rounded-lg border border-[var(--input)] bg-[var(--background)] px-3 py-1.5 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            >
              <option value="external">External / Disabled</option>
              <option value="quickTunnel">Quick Tunnel (*.trycloudflare.com)</option>
              <option value="managedToken">Built-in Token Tunnel</option>
            </select>
          </div>
          <div class="space-y-1">
            <label class="text-xs text-[var(--muted-foreground)]">Protocol</label>
            <select
              v-model="tunnelProtocol"
              class="w-full rounded-lg border border-[var(--input)] bg-[var(--background)] px-3 py-1.5 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            >
              <option value="auto">Auto</option>
              <option value="quic">QUIC</option>
              <option value="http2">HTTP/2</option>
            </select>
          </div>
        </div>

        <div v-if="tunnelMode === 'managedToken'" class="grid gap-3 sm:grid-cols-2">
          <div class="space-y-1">
            <label class="text-xs text-[var(--muted-foreground)]">
              Tunnel Token
              <span v-if="webStore.hasTunnelToken" class="text-emerald-600 dark:text-emerald-400">
                (Saved)
              </span>
            </label>
            <input
              v-model="tunnelTokenInput"
              type="password"
              placeholder="Paste token or cloudflared service command"
              class="w-full rounded-lg border border-[var(--input)] bg-[var(--background)] px-3 py-1.5 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            />
          </div>
          <div class="space-y-1">
            <label class="text-xs text-[var(--muted-foreground)]">Public Hostname (Optional)</label>
            <input
              v-model="publicTunnelUrl"
              type="url"
              placeholder="https://ytm.example.com"
              class="w-full rounded-lg border border-[var(--input)] bg-[var(--background)] px-3 py-1.5 text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            />
          </div>
        </div>

        <label class="inline-flex items-center gap-2 text-xs cursor-pointer">
          <input v-model="autoStartTunnel" type="checkbox" class="h-4 w-4 accent-[var(--primary)]" />
          <span>Auto-start tunnel when Web Host starts</span>
        </label>

        <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div class="flex flex-wrap items-center gap-2">
            <Button variant="outline" size="sm" :disabled="webStore.loading" @click="saveTunnel">
              Save Tunnel Config
            </Button>
            <Button
              v-if="tunnelMode !== 'external'"
              variant="secondary"
              size="sm"
              :disabled="webStore.loading"
              @click="
                webStore.status?.tunnel.status === 'connected' || webStore.status?.tunnel.status === 'starting'
                  ? webStore.stopTunnel()
                  : webStore.startTunnel()
              "
            >
              {{
                webStore.status?.tunnel.status === 'connected' || webStore.status?.tunnel.status === 'starting'
                  ? 'Stop Tunnel'
                  : 'Start Tunnel'
              }}
            </Button>
          </div>

          <Button
            variant="ghost"
            size="sm"
            :disabled="webStore.loading"
            @click="webStore.installCloudflared"
          >
            <Download class="h-3.5 w-3.5" />
            {{
              webStore.status?.tunnel.binary.installed
                ? `cloudflared ${webStore.status.tunnel.binary.version ?? ''}`
                : 'Install cloudflared'
            }}
          </Button>
        </div>

        <div
          v-if="webStore.status?.tunnel.lastError || webStore.error"
          class="flex items-start justify-between gap-2 rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-600 dark:text-red-400"
        >
          <span>{{ webStore.status?.tunnel.lastError || webStore.error }}</span>
          <button
            v-if="webStore.error"
            type="button"
            aria-label="Dismiss error"
            class="shrink-0 rounded p-0.5 hover:bg-red-500/20 cursor-pointer"
            @click="webStore.error = null"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <!-- Poordooytify Plugin Access -->
      <div class="rounded-xl border border-[var(--border)] bg-[var(--muted)]/40 p-4 space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 font-semibold">
            <KeyRound class="h-4 w-4 text-[var(--primary)]" />
            Poordooytify Plugin Access
          </div>
          <Badge :tone="webStore.status?.hasPluginAccessToken ? 'success' : 'neutral'">
            {{ webStore.status?.hasPluginAccessToken ? 'Token Active' : 'No Plugin Token' }}
          </Badge>
        </div>
        <p class="text-xs text-[var(--muted-foreground)] leading-relaxed">
          Optional static token allowing Poordooytify WebView to auto-unlock when Require Passcode is enabled (via <code class="font-mono">?token=</code> or <code class="font-mono">X-Poordooytify-Token</code>).
        </p>
        <div class="flex flex-wrap items-center gap-2">
          <input
            v-model="pluginTokenInput"
            type="text"
            placeholder="Optional 32-char plugin token"
            class="min-w-0 flex-1 rounded-lg border border-[var(--input)] bg-[var(--background)] px-3 py-1.5 font-mono text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
          />
          <Button variant="outline" size="sm" @click="generatePluginToken">Generate</Button>
          <Button size="sm" :disabled="savingPluginToken" @click="savePluginToken(false)">Save</Button>
          <Button
            v-if="pluginTokenInput.trim() || webStore.status?.hasPluginAccessToken"
            variant="ghost"
            size="sm"
            :disabled="savingPluginToken"
            @click="savePluginToken(true)"
          >
            Clear
          </Button>
        </div>
        <div class="rounded-xl border border-[var(--border)] bg-[var(--background)] p-3 space-y-1.5">
          <div class="text-[11px] uppercase tracking-wider text-[var(--muted-foreground)]">
            Example Plugin URL
          </div>
          <div class="font-mono text-xs break-all select-text">{{ pluginExampleUrl }}</div>
          <Button variant="outline" size="sm" @click="copyValue('pluginUrl', pluginExampleUrl)">
            <Check v-if="copiedKey === 'pluginUrl'" class="h-3.5 w-3.5 text-emerald-500" />
            <Copy v-else class="h-3.5 w-3.5" />
            {{ copiedKey === 'pluginUrl' ? 'Copied!' : 'Copy Plugin URL' }}
          </Button>
        </div>
      </div>
    </div>
  </Dialog>
</template>
