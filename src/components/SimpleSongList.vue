<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref } from 'vue';
import { ClipboardPaste, X } from '@lucide/vue';
import Button from '@/components/ui/Button.vue';
import Dialog from '@/components/ui/Dialog.vue';
import { readTextFromClipboard } from '@/utils/clipboard.ts';
import {
  appendClipboardSongs,
  parseSimpleSongRows,
  removeSongFromRawLines,
  type SimpleSongRow,
} from '@/utils/parserPreview.ts';

const props = withDefaults(
  defineProps<{
    rawLines: string;
    disabled?: boolean;
  }>(),
  {
    disabled: false,
  }
);

const emit = defineEmits<{
  (e: 'update:rawLines', value: string): void;
  (e: 'pasted', addedCount: number): void;
}>();

const rows = computed(() => parseSimpleSongRows(props.rawLines));

const pasteFeedback = ref<{ tone: 'success' | 'warning'; text: string } | null>(null);
let feedbackTimer: ReturnType<typeof setTimeout> | null = null;

function showFeedback(tone: 'success' | 'warning', text: string) {
  pasteFeedback.value = { tone, text };
  if (feedbackTimer !== null) clearTimeout(feedbackTimer);
  feedbackTimer = setTimeout(() => {
    pasteFeedback.value = null;
    feedbackTimer = null;
  }, 3200);
}

onBeforeUnmount(() => {
  if (feedbackTimer !== null) clearTimeout(feedbackTimer);
});

const fallbackOpen = ref(false);
const fallbackText = ref('');
const fallbackTextareaRef = ref<HTMLTextAreaElement | null>(null);

function applyPastedText(text: string): boolean {
  const result = appendClipboardSongs(props.rawLines, text);
  if (result.addedCount > 0) {
    emit('update:rawLines', result.nextRawLines);
    emit('pasted', result.addedCount);
    const dupSuffix =
      result.duplicateCount > 0
        ? ` · ${result.duplicateCount} duplicate${result.duplicateCount === 1 ? '' : 's'} skipped`
        : '';
    showFeedback('success', `+${result.addedCount} added${dupSuffix}`);
    return true;
  }

  if (result.duplicateCount > 0) {
    showFeedback(
      'warning',
      `All ${result.duplicateCount} song${result.duplicateCount === 1 ? ' is' : 's are'} already in your list`
    );
    return false;
  }

  showFeedback('warning', 'No valid "Artist - Title" songs found in clipboard');
  return false;
}

async function handlePasteClick() {
  if (props.disabled) return;
  try {
    const text = await readTextFromClipboard();
    if (!text.trim()) {
      showFeedback('warning', 'Clipboard is empty');
      return;
    }
    applyPastedText(text);
  } catch {
    fallbackText.value = '';
    fallbackOpen.value = true;
    await nextTick();
    fallbackTextareaRef.value?.focus();
  }
}

function handleFallbackPaste(e: ClipboardEvent) {
  const pasted = e.clipboardData?.getData('text');
  if (!pasted || !pasted.trim()) return;
  e.preventDefault();
  applyPastedText(pasted);
  fallbackText.value = '';
  fallbackOpen.value = false;
}

function handleFallbackSubmit() {
  if (!fallbackText.value.trim()) return;
  applyPastedText(fallbackText.value);
  fallbackText.value = '';
  fallbackOpen.value = false;
}

function handleRemove(row: SimpleSongRow) {
  if (props.disabled) return;
  emit('update:rawLines', removeSongFromRawLines(props.rawLines, row.dedupeKey));
}
</script>

<template>
  <div class="space-y-2">
    <!-- Empty State -->
    <div
      v-if="rows.length === 0"
      class="rounded-xl border border-dashed border-[var(--border)] bg-[var(--muted)]/25 p-5 text-center space-y-2.5"
    >
      <Button
        variant="outline"
        size="lg"
        class="w-full sm:w-auto"
        :disabled="disabled"
        @click="handlePasteClick"
      >
        <ClipboardPaste class="h-4 w-4" />
        Paste Songs
      </Button>
      <p class="text-xs text-[var(--muted-foreground)]">
        Copy songs from AI or notes, then tap Paste.
      </p>
      <p
        v-if="pasteFeedback"
        :class="[
          'text-xs font-medium',
          pasteFeedback.tone === 'success'
            ? 'text-emerald-600 dark:text-emerald-400'
            : 'text-amber-700 dark:text-amber-300',
        ]"
      >
        {{ pasteFeedback.text }}
      </p>
    </div>

    <!-- Populated State -->
    <template v-else>
      <div class="space-y-1.5">
        <Button
          variant="outline"
          size="md"
          class="w-full justify-center"
          :disabled="disabled"
          @click="handlePasteClick"
        >
          <ClipboardPaste class="h-4 w-4" />
          Paste More
        </Button>

        <p
          v-if="pasteFeedback"
          :class="[
            'text-center text-xs font-medium',
            pasteFeedback.tone === 'success'
              ? 'text-emerald-600 dark:text-emerald-400'
              : 'text-amber-700 dark:text-amber-300',
          ]"
        >
          {{ pasteFeedback.text }}
        </p>
      </div>

      <div
        class="max-h-[min(42dvh,320px)] overflow-y-auto simple-song-scroller rounded-xl border border-[var(--border)] bg-[var(--card)] sm:bg-[var(--background)]"
      >
        <table class="w-full border-collapse text-left">
          <thead class="sr-only">
            <tr>
              <th scope="col">Remove</th>
              <th scope="col">Artist - Title</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-[var(--border)]">
            <tr v-for="row in rows" :key="row.id" class="hover:bg-[var(--muted)]/40 transition-colors">
              <td class="w-9 p-0.5 align-middle">
                <button
                  type="button"
                  :disabled="disabled"
                  :aria-label="`Remove ${row.artistTitle}`"
                  class="inline-flex h-8 w-8 items-center justify-center rounded-md text-[var(--muted-foreground)] hover:bg-red-500/10 hover:text-red-600 dark:hover:text-red-400 transition-colors cursor-pointer disabled:opacity-40"
                  @click="handleRemove(row)"
                >
                  <X class="h-3.5 w-3.5" />
                </button>
              </td>
              <td class="py-1.5 pr-3 pl-0.5 align-middle text-[13px] leading-snug break-words text-[var(--foreground)]">
                {{ row.artistTitle }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </template>

    <!-- Clipboard Read Fallback Modal -->
    <Dialog
      :open="fallbackOpen"
      title="Paste Song List"
      max-width-class="max-w-md"
      @update:open="fallbackOpen = $event"
    >
      <div class="space-y-3 text-xs">
        <p class="text-[var(--muted-foreground)] leading-relaxed">
          Browser clipboard access is blocked here. Tap inside the box below and paste your song list to add it.
        </p>
        <textarea
          ref="fallbackTextareaRef"
          v-model="fallbackText"
          rows="6"
          placeholder="Paste your Artist - Title list here..."
          class="w-full rounded-xl border border-[var(--input)] bg-[var(--background)] p-3 font-mono text-sm sm:text-xs focus:outline-none focus:ring-2 focus:ring-[var(--ring)]"
          @paste="handleFallbackPaste"
        />
        <div class="flex items-center justify-end gap-2">
          <Button variant="ghost" size="sm" @click="fallbackOpen = false">
            Cancel
          </Button>
          <Button
            variant="primary"
            size="sm"
            :disabled="!fallbackText.trim()"
            @click="handleFallbackSubmit"
          >
            Add Songs
          </Button>
        </div>
      </div>
    </Dialog>
  </div>
</template>
