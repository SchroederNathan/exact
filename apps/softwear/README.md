# Softwear

Softwear is Exact’s official e-commerce showcase. Its 46 styles, colors and photos ship with the app. A local Bun server uses SQLite to check availability, price a bag and record a demo order. The store sends no email, takes no payment and ships nothing.

![Softwear’s Eco-Fleece collection in a desktop browser](storefront.png)

## Run the store

[Install Exact from this checkout](../../README.md#install). From the repository root, build the site and start the store in the same terminal.

```sh
cd apps/softwear
mkdir -p ../../target
exact --static-web build . --out ../../target/softwear --json > ../../target/softwear.json
bun server.ts ../../target/softwear
```

Open [localhost:4399](http://localhost:4399/). Keep the build’s JSON file next to the site directory. Exact’s server uses it to check the published files and serve deep links. The site and its API share the origin in [`.env`](.env).

Use fictional details. Anyone with access to this demo can sign in with any email address or open an order by number. The server listens on loopback. Restart it to reset the in-memory stock, accounts and orders. Saved styles and the bag stay in the browser.

## Try a demo order

1. Open [Hoodies](http://localhost:4399/shop?c=hoodies). Filter by size or sort by price, then copy the URL to share the selection.
2. Pick the Challenger Eco-Fleece Hoodie. Choose Eco True Navy and open the photo. Double-click or pinch to zoom.
3. Save the style with the heart, select size S and add one to your bag.
4. Apply `FLEECE10`. The $74 hoodie comes to $72.60 with the discount and standard shipping. Standard shipping is free when the discounted subtotal reaches $75.
5. Choose **Check out**, **Use demo details** and **Place order**. Open your account to find the order and saved style.

Try size 3XL on the same hoodie to see a sold-out size and a restock request. Try a second browser to see stock change after an order. Colors of the same style and size draw from the same inventory.

## How it works

- [`app.contract`](app.contract) declares routes, API calls, the bag and checkout. [`components.contract`](components.contract) holds the storefront and shared views. [`app.forma`](app.forma) defines the colors and bear mark.
- [`catalog.contract`](catalog.contract) gives [`catalog.json`](catalog.json) a type and defines the search, price and stock calculations. The server reads the same data and recalculates totals before accepting an order.
- [`modules/zoom-image`](modules/zoom-image) implements the photo viewer on the web, Apple platforms and Android. A native build needs the module’s source and an API origin reachable from the device. Running `bun server.ts` without a site starts just the local API.
- [`server.ts`](server.ts) checks the combined quantity across colors inside the transaction that decrements stock and writes the order. The account page shows the 50 most recent orders.

## Tests

In `apps/softwear`, run the app tests and exercise the server and published site. The browser tests use the build above and start an isolated store on a spare port. They need Chromium.

```sh
exact test
bun test server.test.ts
EXACT_WEB_DIST=../../target/softwear bun test softwear.test.mjs
```

For the paginated storefront benchmark with recorded replies, see [Shop](../shop).

## Credits

Adapted from the [Softwear template](https://github.com/expo/exact-templates/tree/1294565f08fc4eb0d97982fa488d839a4850ec40/softwear). The retailer listing photos are for this demonstration only. The template’s [photo manifests](https://github.com/expo/exact-templates/tree/1294565f08fc4eb0d97982fa488d839a4850ec40/softwear/app/photos) record their sources. Alternative Apparel is a trademark of its owner. This demo has no affiliation with the brand.
