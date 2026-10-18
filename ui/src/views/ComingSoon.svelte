<script lang="ts">
  let { title, body }: { title: string; body: string } = $props();
</script>

<div class="empty">
  <h2>{title}</h2>
  <p>{body}</p>
</div>

<style>
  .empty {
    flex: 1;
  }
</style>
