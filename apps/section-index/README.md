# Jump by reading on iOS

[Words](app.contract) keeps one section per reading. Filtering removes empty
groups before the list and index read them. The first section holds Search
and optionally Archived. Its empty label and the list’s `searchSectionIndex`
give the magnifier a stable destination.

Drag along the trailing edge or adjust “Section index” with VoiceOver.
The list reserves 24 points for the index on iPhone and iPad. In a route,
put the list directly below the header. For a collapsing title, set
`navigationScroll="words"` on the route or use `viewport-fit="cover"`
on the navigation root.
