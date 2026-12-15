<script lang="ts" data-lang="">
  let x = 1;
</script>
{@const m: Map<string, number> = x}
{@const n = x as Record<string, number>}
{@const f = <T,>(a: T) => a}
{@const cells:Record<string,typeof item>={value:item}}
{@const g: A<B>= x}
{#each xs as x: -1 (x)}{/each}
{#each xs as x: T (x.id)}{/each}
{#snippet row< T >(a: T)}{/snippet}
