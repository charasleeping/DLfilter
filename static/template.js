// Card for local catalogue search results. Built from DOM nodes so database text is never parsed as HTML.
function catalogCardTemplate(work, find_similar_label) {
    const rjid = work.index;
    const badge = (classes, text) => $("<span>", { "class": `badge rounded-pill shadow-sm ${classes}` }).text(text);
    const icon = name => $("<i>", { "class": `fa-solid ${name}` });

    const languageCodes = { JPN: "ja", ENG: "en", CHI: "zh", CHI_HANS: "zh-Hans", CHI_HANT: "zh-Hant", KO_KR: "ko", FRA: "fr", ITA: "it", GER: "de", ESP: "es" };
    const caption = $("<span>", { class: "tag-caption", "aria-hidden": "true" });
    function overlayBadge(classes, symbol, description) {
        const label = symbol + " " + description;
        return badge(classes, symbol).addClass("overlay-tag").attr({ tabindex: 0, "aria-label": label })
            .on("mouseenter focus", () => caption.text(label))
            .on("mouseleave blur", () => caption.empty());
    }
    const work_format = locale_data && locale_data.work_formats[work.type];
    const category = work_format ? work_format.name : work.type;
    const category_color = (work_format && work_format_class[work_format.category_id]) || "light";
    const hidden_options = ["REV", "TRI", "ORW", "RE", "TRS", "workupdate"];
    const option_badges = work.options
        .filter(option => !hidden_options.includes(option))
        .map(option => {
            const symbol = localisation_options[option]?.[lang] || option;
            const description = languageCodes[option]
                ? new Intl.DisplayNames([lang.replace("_", "-")], { type: "language" }).of(languageCodes[option])
                : (card_labels[option] || card_labels.option)[lang];
            return overlayBadge("text-dark-emphasis bg-light-subtle border border-dark-subtle", symbol, description);
        });
    const genre_badges = work.tags
        .filter(genre => locale_data && genre in locale_data.genres)
        .map(genre => badge("text-dark-emphasis bg-primary-subtle border border-primary-subtle", locale_data.genres[genre].name));

    const site = encodeURIComponent(work.siteId || "maniax");
    const product = encodeURIComponent(rjid);
    const work_url = `https://www.dlsite.com/${site}/work/=/product_id/${product}.html`;
    const review_url = `https://www.dlsite.com/${site}/work/reviewlist/=/product_id/${product}.html`;
    const collapse_id = `catalog-collapse-${rjid}`;

    const image = $("<img>", { "class": "rounded-3 shadow-sm", "src": getImgUrl(rjid, work.imageUrl), "alt": work.name || rjid, "loading": "lazy" })
        .one("error", function () {
            this.src = "https://www.dlsite.com/images/web/home/no_img_main.gif";
            this.classList.add("alternative-image");
        });

    const title = $("<b>").text(work.name || rjid);
    const info = $("<div>", { "class": "work-info-container rounded-bottom-3 p-2" }).append(
        $("<div>", { "class": "work-info-title px-1 pb-1" }).append(title),
        $("<div>", { "class": "row justify-content-start" }).append(
            $("<div>", { "class": "col-8" }).append(
                $("<a>", { "href": work_url, "target": "_blank", "rel": "noopener noreferrer", "class": "badge work-info-badge rounded-pill shadow-sm border border-light-subtle" }).append(
                    icon("fa-star"), ` ${(work.rate || 0) / 10} (${work.rateCount || 0})`,
                    $("<span>", { "class": "vr mx-2" }),
                    icon("fa-download"), ` ${work.dlCount || 0}`
                )
            ),
            $("<div>", { "class": "col-4 text-end" }).append(
                $("<a>", { "href": work.reviewCount ? review_url : work_url, "target": "_blank", "rel": "noopener noreferrer", "class": "badge work-info-badge rounded-pill shadow-sm border border-light-subtle" }).append(
                    icon("fa-comment"), ` ${work.reviewCount || 0}`
                )
            )
        )
    );

    const thumb = $("<div>", { "class": "work-thumb" }).append(
        $("<a>", { href: work_url, target: "_blank", rel: "noopener noreferrer" }).append(image),
        $("<div>", { "class": "work-badge-container px-2" }).append(
            overlayBadge(`text-${category_color}-emphasis bg-${category_color}-subtle border border-${category_color}-subtle`, category, localisation.workformat_title[lang]),
            " ", option_badges.flatMap(b => [b, " "]), caption
        ),
        info
    );

    thumb.find(".work-badge-container").on("pointermove", function (event) {
        if (event.pointerType !== "touch") return;
        const hit = document.elementFromPoint(event.clientX, event.clientY)?.closest(".overlay-tag");
        caption.text(hit && this.contains(hit) ? hit.getAttribute("aria-label") : "");
    }).on("pointercancel", () => caption.empty());

    if (Number.isFinite(work.score)) {
        thumb.find(".work-badge-container").prepend(overlayBadge("similarity-score text-dark-emphasis bg-primary-subtle border", `${Math.round(work.score * 100)}%`, card_labels.score[lang]), " ");
    }

    const edition_locale = edition_locales[work.lang];
    const original_locale = edition_locales[work.originalLang];
    if (work.titleToggle && work.originalName && edition_locale && original_locale) {
        const glyph = $("<span>", { "class": "title-toggle-knob lang-glyph" }).text(language_glyphs[edition_locale]);
        const toggle = $("<button>", { "type": "button", "class": "title-toggle", "role": "switch", "aria-checked": "false" }).append(glyph);
        const show_title = original => {
            const locale = original ? original_locale : edition_locale;
            toggle.attr({ "aria-checked": String(original), "aria-label": language_names[locale], "title": language_names[locale] });
            glyph.text(language_glyphs[locale]);
            title.text((original ? work.originalName : work.name) || rjid);
        };
        toggle.on("click", () => show_title(toggle.attr("aria-checked") !== "true"));
        show_title(false);
        thumb.append(toggle);
    }

    const find_similar = rjid_regex.test(rjid)
        ? $("<button>", { "type": "button", "class": "btn btn-sm btn-outline-primary rounded-pill catalog-find-similar", "data-rjid": rjid })
            .append(icon("fa-wand-magic-sparkles"), " ", $("<span>").text(find_similar_label))
        : null;

    const details = $("<div>", { "class": "collapse", "id": collapse_id }).append(
        $("<div>", { "class": "px-3 pt-2 pb-3 work-card-content" }).append(
            $("<div>").append($("<b>").text(work.maker || ""), document.createTextNode(` - ${work.registDate || ""} - ${rjid}`)),
            $("<small>", { "class": "catalog-description" }).text(work.description || ""),
            $("<div>", { "class": "mt-1" }).append(genre_badges.flatMap(b => [b, " "]))
        )
    );

    if (work.reviewerTags?.length) {
        const labels = reviewerLabels[lang] || reviewerLabels.en_US;
        const numbers = new Intl.NumberFormat(lang.replace("_", "-"));
        const section = $("<section>", { class: "reviewer-tags mt-2" }).append($("<b>").text(labels.heading));
        const list = $("<div>", { class: "d-flex flex-wrap gap-1 mt-1" });
        for (const tag of work.reviewerTags) {
            const genre = locale_data?.genres[tag.id];
            if (genre) {
                const label = [genre.name, labels.votes + ": " + numbers.format(tag.votes)].join(" · ");
                list.append(badge("text-secondary-emphasis bg-secondary-subtle border", label));
            }
        }
        if (list.children().length) details.find(".work-card-content").append(section.append(list));
    }

    return $("<div>", { "class": "col-xxl-3 col-xl-4 col-sm-6 col-12" }).append(
        $("<div>", { "class": "work-card catalog-card rounded-3 shadow-sm" }).append(
            thumb,
            $("<div>", { "class": "card-footer-actions d-flex align-items-stretch" }).append(
                $("<button>", { type: "button", class: "card-details-toggle text-start text-truncate text-body-secondary",
                    "data-bs-toggle": "collapse", "data-bs-target": "#" + collapse_id, "aria-controls": collapse_id,
                    "aria-expanded": "false", "aria-label": card_labels.details[lang] + " · " + (work.name || rjid)
                }).append($("<small>").text(work.maker || rjid)),
                find_similar
            ),
            details
        )
    );
}