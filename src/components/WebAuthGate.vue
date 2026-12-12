<script setup lang="ts">
import { ref } from 'vue';
import { Disc3, ListMusic, Lock } from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import {
  formatPasscodeInput,
  loginWithPasscode,
  webAuthError,
} from '@/services/webBackend.ts';
import { isPoordooytifyPlugin } from '@/utils/clientContext.ts';

const passcode = ref('');
const submitting = ref(false);

function handleInput(e: Event) {
  const inputEvent = e as InputEvent;
  const target = e.target as HTMLInputElement;
  const isBackspace = inputEvent.inputType === 'deleteContentBackward';
  passcode.value = formatPasscodeInput(target.value, passcode.value, isBackspace);
}

async function handleSubmit() {
  if (!passcode.value.trim()) return;
  submitting.value = true;
  try {
    await loginWithPasscode(passcode.value);
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <div class="flex min-h-dvh items-center justify-center bg-[var(--background)] px-4 py-6">
    <form
      class="w-full max-w-sm rounded-2xl border border-[var(--border)] bg-[var(--card)] p-5 sm:p-6 shadow-xl space-y-5"
      @submit.prevent="handleSubmit"
    >
      <div class="flex items-center gap-3">
        <div class="flex h-10 w-10 items-center justify-center rounded-xl bg-[var(--primary)] text-[var(--primary-foreground)]">
          <ListMusic v-if="isPoordooytifyPlugin" class="h-5 w-5" />
          <Disc3 v-else class="h-5 w-5" />
        </div>
        <div>
          <h1 class="text-base font-bold">
            {{ isPoordooytifyPlugin ? 'Playlist Builder Access' : 'YTM-Deck Web Access' }}
          </h1>
          <p class="text-xs text-[var(--muted-foreground)]">
            {{ isPoordooytifyPlugin ? 'Enter access code to continue' : 'Enter host passcode to unlock' }}
          </p>
        </div>
      </div>

      <div class="space-y-1.5">
        <label class="text-xs font-medium text-[var(--muted-foreground)]">
          {{ isPoordooytifyPlugin ? 'Access Code' : 'Passcode' }}
        </label>
        <div class="relative">
          <Lock class="absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--muted-foreground)]" />
          <input
            :value="passcode"
            type="text"
            autocomplete="off"
            spellcheck="false"
            placeholder="XXXX-XXXX"
            class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] py-2.5 pl-9 pr-3 font-mono text-base sm:text-sm tracking-widest uppercase focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
            @input="handleInput"
          />
        </div>
      </div>

      <div v-if="webAuthError" class="text-xs text-red-600 dark:text-red-400">
        {{ webAuthError }}
      </div>

      <Button type="submit" class="w-full" :disabled="submitting || passcode.length < 4">
        {{
          submitting
            ? 'Verifying...'
            : isPoordooytifyPlugin
              ? 'Unlock'
              : 'Unlock YTM-Deck'
        }}
      </Button>
    </form>
  </div>
</template>
