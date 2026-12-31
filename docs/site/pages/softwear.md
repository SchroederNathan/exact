# Softwear

Softwear is Exact’s official e-commerce showcase. The app ships with photos
and details for 46 styles. A local store tracks inventory, applies promotions
and records demo orders. Nothing is charged or shipped.

## Run the store

Install Exact from the repository and run these commands from its root.
The build writes a site and a JSON file that the server uses to serve the
published routes.

```sh
cd apps/softwear
mkdir -p ../../target
exact --static-web build . --out ../../target/softwear --json > ../../target/softwear.json
bun server.ts ../../target/softwear
```

Open [Softwear on localhost](http://localhost:4399/). Use fictional details.
Anyone with access to the demo can sign in with any email address.
Restarting the server clears the in-memory accounts, orders and stock.

## Follow an order

1. Choose **Shop hoodies**. Set a size and sort by price. Copy the address
   into a new tab to open the same filters.
2. Open the Challenger Eco-Fleece Hoodie, choose Eco True Navy and tap the
   photo to zoom. Save the style with the heart.
3. Choose size S and add one hoodie to your bag. Apply `FLEECE10` to take
   $7.40 off the $74 price. Standard shipping adds $6.
4. Choose **Check out**, **Use demo details** and **Place order**. The order
   page shows the $72.60 total. Open your account to find the receipt and
   your saved style.

## Trace the data

[`catalog.contract`](../../@main/apps/softwear/catalog.contract) declares
the product data and functions for matching styles and calculating totals.
[`app.contract`](../../@main/apps/softwear/app.contract) reads the filters
from the URL. Selecting a product requests its stock by size. Opening a
saved bag checks its lines against the store again.

At checkout [the server](../../@main/apps/softwear/server.ts) looks up
prices in the same catalog. It combines quantities across colors of each
style and size, checks stock and records the order in one SQLite transaction.
Try ordering the last units from another browser. A refusal keeps the bag
available for editing.

For an example that answers requests from files and tests paging through
collections, see [Shop](shop.md).
