# Alder & Spindle

For Exact’s official e-commerce showcase, [run Softwear](../softwear).

Alder & Spindle is a benchmark for paginated collections, search, product
pages and cart updates. The tests answer requests to the fictional storefront
with replies in `data/`. Opening this app without those replies shows a retry
screen. See the [Shop guide](../../docs/site/pages/shop.md).

## Check the example

```sh
python3 apps/shop/generate_data.py --check
bun test apps/shop/shop.test.mjs
```

The first command reports reply files that are missing, edited or unexpected.
The second builds release and development sites with
`exact --static-web build`, answers their requests from `data/`, and drives
them in Chromium. Set `CHROME` to use an installed browser.

## Enter an item code

On the Search tab, enter an item code such as `jkt-12` and submit it. The
[app-owned input](modules/item-entry/) emits the text. The [item-code
service](modules/item-code/) normalizes it to `JKT-12` before the screen
searches. See [building an app-owned module](../../modules/AUTHORING.md).
