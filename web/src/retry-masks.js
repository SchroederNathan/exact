function retryMasks() {
  for (const icon of r.querySelectorAll('svg[mask^="url(/assets/"]')) {
    const mask = icon.getAttribute('mask');
    icon.removeAttribute('mask');
    // WebKit can coalesce the two writes and keep the failed request.
    getComputedStyle(icon).maskImage;
    /*templates{*/const image = icon.querySelector('image[href^="/assets/"]');
    if (image) image.setAttributeNode(image.removeAttributeNode(image.getAttributeNode('href')));
    /*}else{*//*}templates*/icon.setAttribute('mask', mask);
  }
}
addEventListener('online', retryMasks);
r.addEventListener('exact-retire', () => removeEventListener('online', retryMasks), {once:true});
