<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { Check, Copy, ExternalLink } from '@lucide/vue';
import Dialog from '@/components/ui/Dialog.vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';
import { useGeneratorStore } from '@/stores/generatorStore.ts';
import { openExternalUrl } from '@/services/platform.ts';
import { isPoordooytifyPlugin } from '@/utils/clientContext.ts';
import {
  AI_CHAT_TARGETS,
  buildAiPlaylistPrompt,
  summarizeAiPromptContext,
  type AiPromptContext,
} from '@/utils/aiPrompt.ts';
import { copyTextToClipboard } from '@/utils/clipboard.ts';
import { useTransientFlag } from '@/utils/useTransientFlag.ts';

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  (e: 'update:open', value: boolean): void;
}>();

const gen = useGeneratorStore();
const includeContext = ref(true);
const copyError = ref<string | null>(null);
const { active: copied, trigger: triggerCopied } = useTransientFlag(1800);

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      includeContext.value = true;
      copyError.value = null;
    }
  }
);

const promptContext = computed<AiPromptContext>(() => ({
  mode: gen.mode,
  playlistName: gen.playlistName,
  playlistDescription: gen.playlistDescription,
  appendPlaylistTitle: gen.appendPlaylistTitle,
  appendPlaylistItemCount: gen.appendPlaylistItemCount,
  rawLines: gen.rawLines,
  includeContext: includeContext.value,
  brand: isPoordooytifyPlugin ? 'poordooytify' : 'ytm-deck',
}));

const contextSummary = computed(() => summarizeAiPromptContext(promptContext.value));
const promptText = computed(() => buildAiPlaylistPrompt(promptContext.value));

async function handleCopy() {
  copyError.value = null;
  try {
    await copyTextToClipboard(promptText.value);
    triggerCopied();
  } catch (e) {
    copyError.value = e instanceof Error ? e.message : String(e);
  }
}
</script>

<template>
  <Dialog
    :open="open"
    title="AI Playlist Prompt"
    max-width-class="max-w-2xl"
    @update:open="emit('update:open', $event)"
  >
    <div class="space-y-4">
      <p class="text-xs text-[var(--muted-foreground)] leading-relaxed">
        Paste this prompt into Gemini or ChatGPT, answer the quick grill-me options, then paste the
        generated <code class="font-mono">Artist - Title</code> block back into the Song List editor.
      </p>

      <div class="flex flex-wrap items-center justify-between gap-2">
        <label class="inline-flex items-center gap-2 text-xs font-medium cursor-pointer">
          <input v-model="includeContext" type="checkbox" class="h-4 w-4 accent-[var(--primary)]" />
          <span>Include current form context</span>
        </label>
        <Badge :tone="contextSummary.hasContext && includeContext ? 'accent' : 'neutral'">
          {{ includeContext ? contextSummary.label : 'Context excluded' }}
        </Badge>
      </div>

      <pre
        class="max-h-[42vh] overflow-y-auto whitespace-pre-wrap break-words rounded-xl border border-[var(--border)] bg-[var(--muted)]/40 p-3.5 font-mono text-xs leading-relaxed text-[var(--foreground)] select-text"
      >{{ promptText }}</pre>

      <div
        v-if="copyError"
        class="rounded-xl border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-xs text-red-600 dark:text-red-400"
      >
        {{ copyError }}
      </div>

      <div class="flex flex-col-reverse gap-2 pt-1 sm:flex-row sm:items-center sm:justify-between">
        <div class="grid grid-cols-2 gap-2 sm:flex sm:flex-wrap sm:items-center">
          <Button
            v-for="target in AI_CHAT_TARGETS"
            :key="target.id"
            variant="outline"
            size="sm"
            @click="openExternalUrl(target.url)"
          >
            <ExternalLink class="h-3.5 w-3.5" />
            {{ target.label }}
          </Button>
        </div>

        <Button variant="primary" size="sm" class="w-full sm:w-auto" @click="handleCopy">
          <Check v-if="copied" class="h-3.5 w-3.5" />
          <Copy v-else class="h-3.5 w-3.5" />
          {{ copied ? 'Copied!' : 'Copy Prompt' }}
        </Button>
      </div>
    </div>
  </Dialog>
</template>
