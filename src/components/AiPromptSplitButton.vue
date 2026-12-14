<script setup lang="ts">
import {
  Check,
  ChevronDown,
  Disc3,
  ListFilter,
  Sparkles,
  WandSparkles,
} from '@lucide/vue';
import {
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuRoot,
  DropdownMenuTrigger,
} from 'reka-ui';
import {
  AI_PROMPT_DROPDOWN_PRESETS,
  type AiPromptPreset,
} from '@/utils/aiPrompt.ts';

withDefaults(
  defineProps<{
    size?: 'sm' | 'lg';
    variant?: 'accent' | 'outline';
    primaryLabel: string;
    copiedLabel?: string | null;
    disabled?: boolean;
  }>(),
  {
    size: 'sm',
    variant: 'outline',
    copiedLabel: null,
    disabled: false,
  }
);

const emit = defineEmits<{
  (e: 'copy', preset: AiPromptPreset): void;
}>();

function iconForPreset(id: AiPromptPreset) {
  switch (id) {
    case 'greatest-hits':
      return Disc3;
    case 'reformat-messy':
      return ListFilter;
    case 'mood-occasion':
      return Sparkles;
    default:
      return WandSparkles;
  }
}
</script>

<template>
  <DropdownMenuRoot>
    <div
      :class="[
        'inline-flex items-stretch overflow-hidden rounded-lg border transition-colors',
        size === 'lg' ? 'w-full' : 'w-auto',
        variant === 'accent'
          ? 'border-[var(--accent-border)] bg-[var(--accent-bg)]/40'
          : 'border-[var(--border)] bg-transparent',
        disabled ? 'opacity-50 pointer-events-none' : '',
      ]"
    >
      <button
        type="button"
        :disabled="disabled"
        :title="`Copy AI curation prompt`"
        :class="[
          'inline-flex flex-1 items-center justify-center gap-2 font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[var(--ring)] cursor-pointer min-w-0',
          size === 'lg' ? 'h-11 px-4 text-sm' : 'h-8 px-3 text-xs',
          variant === 'accent'
            ? 'hover:bg-[var(--accent-bg)]/70 text-[var(--foreground)]'
            : 'hover:bg-[var(--muted)] text-[var(--foreground)]',
        ]"
        @click="emit('copy', 'curator')"
      >
        <Check
          v-if="copiedLabel"
          :class="['shrink-0 text-emerald-500', size === 'lg' ? 'h-4 w-4' : 'h-3.5 w-3.5']"
        />
        <WandSparkles
          v-else
          :class="[
            'shrink-0',
            size === 'lg' ? 'h-4 w-4' : 'h-3.5 w-3.5',
            variant === 'accent' ? 'text-[var(--accent-fg)]' : '',
          ]"
        />
        <span class="truncate">{{ copiedLabel || primaryLabel }}</span>
      </button>

      <DropdownMenuTrigger as-child>
        <button
          type="button"
          :disabled="disabled"
          aria-label="More AI prompt options"
          title="More AI prompt options"
          :class="[
            'inline-flex shrink-0 items-center justify-center border-l transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[var(--ring)] cursor-pointer',
            size === 'lg' ? 'w-11 h-11' : 'w-8 h-8',
            variant === 'accent'
              ? 'border-[var(--accent-border)] hover:bg-[var(--accent-bg)]/70 text-[var(--foreground)]'
              : 'border-[var(--border)] hover:bg-[var(--muted)] text-[var(--muted-foreground)] hover:text-[var(--foreground)]',
          ]"
        >
          <ChevronDown :class="size === 'lg' ? 'h-4 w-4' : 'h-3.5 w-3.5'" />
        </button>
      </DropdownMenuTrigger>
    </div>

    <DropdownMenuPortal>
      <DropdownMenuContent
        align="end"
        :side-offset="6"
        class="z-50 w-72 max-w-[calc(100vw-1.5rem)] rounded-xl border border-[var(--border)] bg-[var(--card)] p-1.5 text-[var(--card-foreground)] shadow-xl focus:outline-none"
      >
        <DropdownMenuItem
          v-for="preset in AI_PROMPT_DROPDOWN_PRESETS"
          :key="preset.id"
          class="flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors outline-none cursor-pointer data-[highlighted]:bg-[var(--muted)]"
          @select="emit('copy', preset.id)"
        >
          <component
            :is="iconForPreset(preset.id)"
            class="mt-0.5 h-4 w-4 shrink-0 text-[var(--primary)]"
          />
          <div class="min-w-0 flex-1 space-y-0.5">
            <div class="text-xs font-semibold leading-snug text-[var(--foreground)]">
              {{ preset.label }}
            </div>
            <div class="text-[11px] leading-snug text-[var(--muted-foreground)]">
              {{ preset.description }}
            </div>
          </div>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
</template>
