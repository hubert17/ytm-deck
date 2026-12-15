<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  AlertCircle,
  CheckCircle2,
  ExternalLink,
  Monitor,
  Smartphone,
  Trash2,
  Upload,
} from '@lucide/vue';
import Dialog from '@/components/ui/Dialog.vue';
import Button from '@/components/ui/Button.vue';
import { openExternalUrl, isDesktopHostRef } from '@/services/platform.ts';
import { isPoordooytifyPlugin } from '@/utils/clientContext.ts';
import { useAuthStore } from '@/stores/authStore.ts';
import { useDownloadStore } from '@/stores/downloadStore.ts';

const props = defineProps<{
  open: boolean;
  batchId?: string | null;
}>();

const emit = defineEmits<{
  (e: 'update:open', value: boolean): void;
}>();

const authStore = useAuthStore();
const downloadStore = useDownloadStore();

function detectDefaultPlatform(): 'android' | 'desktop' {
  if (isDesktopHostRef.value) return 'desktop';
  if (typeof navigator !== 'undefined' && /android|mobile|iphone|ipad/i.test(navigator.userAgent)) {
    return 'android';
  }
  return isPoordooytifyPlugin ? 'android' : 'desktop';
}

const activeGuide = ref<'android' | 'desktop'>(detectDefaultPlatform());
const pickedFilename = ref('');
const cookieText = ref('');
const submitting = ref(false);
const clearing = ref(false);
const errorMessage = ref<string | null>(null);
const fileInputRef = ref<HTMLInputElement | null>(null);

const cookiePoolCount = computed(
  () =>
    authStore.settingsView?.cookiePoolCount ??
    (authStore.settingsView?.hasCookiesFile ? 1 : 0)
);
const cookiePoolCaption = computed(() => {
  const n = cookiePoolCount.value;
  if (n === 0) return 'No cookies in pool';
  return `${n} ${n === 1 ? 'cookie' : 'cookies'} in pool`;
});
const hasSavedCookie = computed(() => cookiePoolCount.value > 0);
const canSubmit = computed(() => cookieText.value.trim().length > 0 && !submitting.value && !clearing.value);

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      activeGuide.value = detectDefaultPlatform();
      pickedFilename.value = '';
      cookieText.value = '';
      errorMessage.value = null;
      if (fileInputRef.value) {
        fileInputRef.value.value = '';
      }
    }
  }
);

async function handleFileSelected(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  errorMessage.value = null;
  if (file.size > 2 * 1024 * 1024) {
    errorMessage.value = 'That file is too large (max 2 MB). Please pick your exported cookies.txt file.';
    pickedFilename.value = '';
    return;
  }
  try {
    const text = await file.text();
    pickedFilename.value = file.name;
    cookieText.value = text;
  } catch {
    errorMessage.value = 'Could not read that file. Try picking it again or pasting the text below.';
  }
}

async function handleSaveCookie() {
  const content = cookieText.value.trim();
  if (!content) {
    errorMessage.value = 'Please choose a cookies.txt file or paste its text first.';
    return;
  }
  submitting.value = true;
  errorMessage.value = null;
  try {
    await authStore.uploadCookiesText(content);
    const targetBatchId = props.batchId;
    emit('update:open', false);
    if (targetBatchId) {
      await downloadStore.retryFailed(targetBatchId);
    }
  } catch (e) {
    errorMessage.value = e instanceof Error ? e.message : String(e);
  } finally {
    submitting.value = false;
  }
}

async function handleClearAndRetry() {
  clearing.value = true;
  errorMessage.value = null;
  try {
    await authStore.clearCookies();
    const targetBatchId = props.batchId;
    emit('update:open', false);
    if (targetBatchId) {
      await downloadStore.retryFailed(targetBatchId);
    }
  } catch (e) {
    errorMessage.value = e instanceof Error ? e.message : String(e);
  } finally {
    clearing.value = false;
  }
}
</script>

<template>
  <Dialog
    :open="open"
    title="Change YouTube Cookie"
    max-width-class="max-w-lg"
    @update:open="emit('update:open', $event)"
  >
    <div class="space-y-4 text-sm">
      <div class="space-y-1">
        <p class="text-xs text-[var(--muted-foreground)] leading-relaxed">
          YouTube temporarily paused downloads on the current session. Sign in to YouTube Music in a Private / Incognito tab with a fresh or spare Google account and add its <code class="font-mono">cookies.txt</code> file to the pool to keep going longer.
        </p>
        <p class="text-[11px] font-medium text-[var(--muted-foreground)]">
          {{ cookiePoolCaption }}
        </p>
      </div>

      <!-- Android / Desktop Switcher -->
      <div
        role="tablist"
        aria-label="Device instructions"
        class="grid grid-cols-2 rounded-xl bg-[var(--muted)] p-1"
      >
        <button
          type="button"
          role="tab"
          :aria-selected="activeGuide === 'android'"
          :class="[
            'inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs font-medium transition-colors cursor-pointer',
            activeGuide === 'android'
              ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
          ]"
          @click="activeGuide = 'android'"
        >
          <Smartphone class="h-3.5 w-3.5" />
          Android Phone
        </button>
        <button
          type="button"
          role="tab"
          :aria-selected="activeGuide === 'desktop'"
          :class="[
            'inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs font-medium transition-colors cursor-pointer',
            activeGuide === 'desktop'
              ? 'bg-[var(--card)] text-[var(--foreground)] shadow-xs'
              : 'text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
          ]"
          @click="activeGuide = 'desktop'"
        >
          <Monitor class="h-3.5 w-3.5" />
          Desktop / Laptop
        </button>
      </div>

      <!-- Step-by-Step Guide -->
      <ol
        v-if="activeGuide === 'android'"
        class="space-y-3 rounded-xl border border-[var(--border)] bg-[var(--background)] p-3.5 text-xs leading-relaxed"
      >
        <li class="flex items-start gap-2.5">
          <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)] text-[11px] font-bold text-[var(--primary-foreground)]">
            1
          </span>
          <div class="space-y-1.5 min-w-0">
            <div>
              In the <strong>Firefox</strong> app, tap <strong>⋮ menu → Extensions</strong>, install <strong>Get cookies.txt LOCALLY</strong>, then tap it and turn <strong>ON</strong> <strong>"Run in private browsing"</strong>.
              <span class="text-[var(--muted-foreground)]"> (Chrome on Android doesn't support cookie add-ons.)</span>
            </div>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-lg border border-[var(--border)] bg-[var(--card)] px-2.5 py-1 text-[11px] font-medium hover:bg-[var(--muted)] cursor-pointer"
              @click="openExternalUrl('https://addons.mozilla.org/en-US/android/addon/get-cookies-txt-locally/')"
            >
              <ExternalLink class="h-3 w-3" />
              Get Firefox Add-on
            </button>
          </div>
        </li>

        <li class="flex items-start gap-2.5">
          <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)] text-[11px] font-bold text-[var(--primary-foreground)]">
            2
          </span>
          <div class="space-y-1.5 min-w-0">
            <div>
              Open a <strong>Private tab</strong> in Firefox (tap the mask icon) and sign in to <strong>music.youtube.com</strong>.
              <span class="text-[var(--muted-foreground)]"> (A spare Google account works best!)</span>
            </div>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-lg border border-[var(--border)] bg-[var(--card)] px-2.5 py-1 text-[11px] font-medium hover:bg-[var(--muted)] cursor-pointer"
              @click="openExternalUrl('https://music.youtube.com')"
            >
              <ExternalLink class="h-3 w-3" />
              Open music.youtube.com
            </button>
          </div>
        </li>

        <li class="flex items-start gap-2.5">
          <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)] text-[11px] font-bold text-[var(--primary-foreground)]">
            3
          </span>
          <div>
            Tap <strong>⋮ → Extensions → Get cookies.txt LOCALLY → Export</strong> to save <code class="font-mono">cookies.txt</code> to Downloads, then <strong>close the Private tab</strong> <span class="text-[var(--muted-foreground)]">(don't sign out — just close it so YouTube won't expire the cookie)</span> and choose that file below.
          </div>
        </li>
      </ol>

      <ol
        v-else
        class="space-y-3 rounded-xl border border-[var(--border)] bg-[var(--background)] p-3.5 text-xs leading-relaxed"
      >
        <li class="flex items-start gap-2.5">
          <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)] text-[11px] font-bold text-[var(--primary-foreground)]">
            1
          </span>
          <div class="space-y-1.5 min-w-0">
            <div>
              Install <strong>Get cookies.txt LOCALLY</strong> in Chrome, Edge, or Firefox, and allow it in <strong>Incognito / Private</strong> mode in your browser's Extensions settings.
            </div>
            <div class="flex flex-wrap gap-1.5">
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded-lg border border-[var(--border)] bg-[var(--card)] px-2.5 py-1 text-[11px] font-medium hover:bg-[var(--muted)] cursor-pointer"
                @click="openExternalUrl('https://chromewebstore.google.com/detail/get-cookiestxt-locally/cclelndahbckbenkjhflpdbgdldlbecc')"
              >
                <ExternalLink class="h-3 w-3" />
                Chrome / Edge Add-on
              </button>
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded-lg border border-[var(--border)] bg-[var(--card)] px-2.5 py-1 text-[11px] font-medium hover:bg-[var(--muted)] cursor-pointer"
                @click="openExternalUrl('https://addons.mozilla.org/en-US/firefox/addon/get-cookies-txt-locally/')"
              >
                <ExternalLink class="h-3 w-3" />
                Firefox Add-on
              </button>
            </div>
          </div>
        </li>

        <li class="flex items-start gap-2.5">
          <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)] text-[11px] font-bold text-[var(--primary-foreground)]">
            2
          </span>
          <div class="space-y-1.5 min-w-0">
            <div>
              Open an <strong>Incognito / Private window</strong>, sign in to <strong>music.youtube.com</strong> <span class="text-[var(--muted-foreground)]">(ideally with a spare Google account)</span>, and click the extension → <strong>Export</strong>.
            </div>
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-lg border border-[var(--border)] bg-[var(--card)] px-2.5 py-1 text-[11px] font-medium hover:bg-[var(--muted)] cursor-pointer"
              @click="openExternalUrl('https://music.youtube.com')"
            >
              <ExternalLink class="h-3 w-3" />
              Open music.youtube.com
            </button>
          </div>
        </li>

        <li class="flex items-start gap-2.5">
          <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-[var(--primary)] text-[11px] font-bold text-[var(--primary-foreground)]">
            3
          </span>
          <div>
            <strong>Close the Incognito / Private window</strong> <span class="text-[var(--muted-foreground)]">(don't sign out)</span> and upload your saved <code class="font-mono">cookies.txt</code> file below.
          </div>
        </li>
      </ol>

      <!-- Upload / Paste Form -->
      <form class="space-y-3" @submit.prevent="handleSaveCookie">
        <div>
          <input
            id="yt-cookie-file"
            ref="fileInputRef"
            type="file"
            name="cookiesFile"
            accept=".txt,text/plain"
            class="sr-only"
            @change="handleFileSelected"
          />
          <label
            for="yt-cookie-file"
            class="flex min-h-12 w-full cursor-pointer items-center justify-center gap-2 rounded-xl border-2 border-dashed border-[var(--input)] bg-[var(--background)] px-4 py-3 text-xs font-medium hover:border-[var(--primary)] hover:bg-[var(--muted)]/50 transition-colors"
          >
            <CheckCircle2 v-if="pickedFilename" class="h-4 w-4 shrink-0 text-emerald-500" />
            <Upload v-else class="h-4 w-4 shrink-0 text-[var(--primary)]" />
            <span class="truncate">
              {{ pickedFilename ? `Selected: ${pickedFilename}` : 'Choose cookies.txt File' }}
            </span>
          </label>
        </div>

        <details class="rounded-xl border border-[var(--border)] bg-[var(--background)]/60 px-3 py-2">
          <summary class="cursor-pointer text-xs font-medium text-[var(--muted-foreground)] hover:text-[var(--foreground)] select-none">
            Or paste cookies.txt text instead
          </summary>
          <div class="mt-2 space-y-1.5">
            <label for="yt-cookie-text" class="block text-[11px] text-[var(--muted-foreground)]">
              Paste the exported Netscape <code class="font-mono">cookies.txt</code> contents below
            </label>
            <textarea
              id="yt-cookie-text"
              v-model="cookieText"
              name="cookiesText"
              rows="4"
              autocorrect="off"
              autocapitalize="none"
              spellcheck="false"
              placeholder="# Netscape HTTP Cookie File&#10;.youtube.com	TRUE	/	TRUE	..."
              class="w-full rounded-lg border border-[var(--input)] bg-[var(--card)] p-2.5 font-mono text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            />
          </div>
        </details>

        <div
          v-if="errorMessage"
          role="alert"
          class="flex items-start gap-2 rounded-xl border border-red-500/35 bg-red-500/10 px-3 py-2 text-xs text-red-600 dark:text-red-400"
        >
          <AlertCircle class="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>{{ errorMessage }}</span>
        </div>

        <div class="flex flex-col gap-2 pt-1">
          <Button
            type="submit"
            variant="primary"
            size="lg"
            class="w-full"
            :disabled="!canSubmit"
          >
            {{
              submitting
                ? 'Adding Cookie...'
                : batchId
                  ? 'Add Cookie & Retry Failed'
                  : 'Add Cookie to Pool'
            }}
          </Button>

          <Button
            v-if="isDesktopHostRef && hasSavedCookie"
            type="button"
            variant="ghost"
            size="sm"
            class="w-full text-[var(--muted-foreground)]"
            :disabled="submitting || clearing"
            @click="handleClearAndRetry"
          >
            <Trash2 class="h-3.5 w-3.5" />
            {{
              clearing
                ? 'Clearing...'
                : batchId
                  ? `Clear All Cookies (${cookiePoolCount}) & Retry`
                  : `Clear All Cookies (${cookiePoolCount})`
            }}
          </Button>
        </div>
      </form>
    </div>
  </Dialog>
</template>
