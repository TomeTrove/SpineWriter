<script lang="ts">
  let { title, text }: { title: string; text: string } = $props();
</script>

<div class="placeholder">
  <h2>{title}</h2>
  <p>{text}</p>
</div>

<style>
  .placeholder {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: #6e6e6e;
    text-align: center;
  }

  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: #9d9d9d;
  }

  p {
    margin: 0;
  }
</style>
