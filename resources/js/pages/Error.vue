<script setup lang="ts">
defineProps<{ status?: number; message?: string }>();
</script>

<template>
    <main class="mx-auto flex min-h-screen max-w-xl flex-col items-center justify-center gap-4 px-6 text-center">
        <p class="text-5xl font-semibold text-zinc-900">{{ status ?? 500 }}</p>
        <p class="text-zinc-600">{{ message ?? '服务器内部错误' }}</p>
        <a class="text-sm text-zinc-600 underline" href="/">返回首页</a>
    </main>
</template>
