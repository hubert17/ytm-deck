import { onBeforeUnmount, ref } from 'vue';

export function useTransientFlag(durationMs = 1800) {
  const active = ref(false);
  let timer: ReturnType<typeof setTimeout> | null = null;

  function reset() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    active.value = false;
  }

  function trigger() {
    if (timer !== null) {
      clearTimeout(timer);
    }
    active.value = true;
    timer = setTimeout(() => {
      active.value = false;
      timer = null;
    }, durationMs);
  }

  onBeforeUnmount(reset);

  return { active, trigger, reset };
}

export function useTransientKey(durationMs = 1800) {
  const activeKey = ref<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  function reset() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    activeKey.value = null;
  }

  function trigger(key: string) {
    if (timer !== null) {
      clearTimeout(timer);
    }
    activeKey.value = key;
    timer = setTimeout(() => {
      activeKey.value = null;
      timer = null;
    }, durationMs);
  }

  onBeforeUnmount(reset);

  return { activeKey, trigger, reset };
}

export function useConfirmAction(timeoutMs = 3000) {
  const confirmingKey = ref<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  function cancel() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    confirmingKey.value = null;
  }

  function requestOrConfirm(key: string, onConfirm: () => void | Promise<void>) {
    if (confirmingKey.value === key) {
      cancel();
      void onConfirm();
      return true;
    }
    if (timer !== null) {
      clearTimeout(timer);
    }
    confirmingKey.value = key;
    timer = setTimeout(() => {
      confirmingKey.value = null;
      timer = null;
    }, timeoutMs);
    return false;
  }

  onBeforeUnmount(cancel);

  return { confirmingKey, requestOrConfirm, cancel };
}
