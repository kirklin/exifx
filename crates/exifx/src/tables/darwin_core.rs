// SPDX-License-Identifier: GPL-3.0-or-later
//! Darwin Core XMP tags.

use super::{print_date, Cx};
use super::def::{key, Namespace, TableDef};
use super::def::Attr::*;
use crate::formats::xmp::{format_xmp_date, xmp_date};
use crate::value::*;

pub static EVENT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("day", "", &[Group2("Time"), Writable("integer")]),
        key("earliestDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("endDayOfYear", "", &[Group2("Time"), Writable("integer")]),
        key("eventDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("eventID", "", &[Avoid]),
        key("eventRemarks", "", &[Writable("lang-alt")]),
        key("eventTime", "", &[
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            ValueConvInv(|v, _| format_xmp_date(&v.to_str()).unwrap_or_else(|| v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(event_date_inv),
        ]),
        key("eventType", "", &[]),
        key("fieldNotes", "", &[]),
        key("fieldNumber", "", &[]),
        key("habitat", "", &[]),
        key("latestDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("month", "", &[Group2("Time"), Writable("integer")]),
        key("parentEventID", "", &[]),
        key("sampleSizeUnit", "", &[]),
        key("sampleSizeValue", "", &[]),
        key("samplingEffort", "", &[]),
        key("samplingProtocol", "", &[]),
        key("startDayOfYear", "", &[Group2("Time"), Writable("integer")]),
        key("verbatimEventDate", "", &[Group2("Time")]),
        key("year", "", &[Group2("Time"), Writable("integer")]),
    ],
    ..TableDef::new("DarwinCore Event")
};

pub static MATERIAL_SAMPLE: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[key("materialSampleID", "", &[])],
    ..TableDef::new("DarwinCore MaterialSample")
};

pub static DARWIN_CORE_GEOLOGICAL_CONTEXT_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("bed", "", &[]),
        key("earliestAgeOrLowestStage", "", &[]),
        key("earliestEonOrLowestEonothem", "", &[]),
        key("earliestEpochOrLowestSeries", "", &[]),
        key("earliestEraOrLowestErathem", "", &[]),
        key("earliestPeriodOrLowestSystem", "", &[]),
        key("formation", "", &[]),
        key("geologicalContextID", "", &[]),
        key("group", "", &[]),
        key("highestBiostratigraphicZone", "", &[]),
        key("latestAgeOrHighestStage", "", &[]),
        key("latestEonOrHighestEonothem", "", &[]),
        key("latestEpochOrHighestSeries", "", &[]),
        key("latestEraOrHighestErathem", "", &[]),
        key("latestPeriodOrHighestSystem", "", &[]),
        key("lithostratigraphicTerms", "", &[]),
        key("lowestBiostratigraphicZone", "", &[]),
        key("member", "", &[]),
    ],
    ..TableDef::new("DarwinCore GeologicalContext")
};

pub static DARWIN_CORE_IDENTIFICATION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("dateIdentified", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("identificationID", "", &[]),
        key("identificationQualifier", "", &[]),
        key("identificationReferences", "", &[]),
        key("identificationRemarks", "", &[]),
        key("identificationVerificationStatus", "", &[]),
        key("identifiedBy", "", &[]),
        key("identifiedByID", "", &[]),
        key("typeStatus", "", &[]),
        key("verbatimIdentification", "", &[]),
    ],
    ..TableDef::new("DarwinCore Identification")
};

pub static DARWIN_CORE_MEASUREMENT_OR_FACT_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("measurementAccuracy", "", &[Format("real")]),
        key("measurementDeterminedBy", "", &[]),
        key("measurementDeterminedDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("measurementID", "", &[]),
        key("measurementMethod", "", &[]),
        key("measurementRemarks", "", &[]),
        key("measurementType", "", &[]),
        key("measurementUnit", "", &[]),
        key("measurementValue", "", &[]),
        key("parentMeasurementID", "", &[]),
    ],
    ..TableDef::new("DarwinCore MeasurementOrFact")
};

pub static DARWIN_CORE_OCCURRENCE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("associatedMedia", "", &[]),
        key("associatedOccurrences", "", &[]),
        key("associatedReferences", "", &[]),
        key("associatedSequences", "", &[]),
        key("associatedTaxa", "", &[]),
        key("behavior", "", &[]),
        key("caste", "", &[]),
        key("catalogNumber", "", &[]),
        key("degreeOfEstablishment", "", &[]),
        key("disposition", "", &[]),
        key("establishmentMeans", "", &[]),
        key("georeferenceVerificationStatus", "", &[]),
        key("individualCount", "", &[]),
        key("individualID", "", &[]),
        key("lifeStage", "", &[]),
        key("occurrenceDetails", "", &[]),
        key("occurrenceID", "", &[]),
        key("occurrenceRemarks", "", &[]),
        key("occurrenceStatus", "", &[]),
        key("organismQuantity", "", &[]),
        key("organismQuantityType", "", &[]),
        key("otherCatalogNumbers", "", &[]),
        key("pathway", "", &[]),
        key("preparations", "", &[]),
        key("previousIdentifications", "", &[]),
        key("recordNumber", "", &[]),
        key("recordedBy", "", &[]),
        key("recordedByID", "", &[]),
        key("reproductiveCondition", "", &[]),
        key("sex", "", &[]),
        key("vitality", "", &[]),
    ],
    ..TableDef::new("DarwinCore Occurrence")
};

pub static DARWIN_CORE_ORGANISM_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("associatedOccurrences", "", &[]),
        key("associatedOrganisms", "", &[]),
        key("organismID", "", &[]),
        key("organismName", "", &[]),
        key("organismRemarks", "", &[]),
        key("organismScope", "", &[]),
        key("previousIdentifications", "", &[]),
    ],
    ..TableDef::new("DarwinCore Organism")
};

pub static DARWIN_CORE_RECORD_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("basisOfRecord", "", &[]),
        key("collectionCode", "", &[]),
        key("collectionID", "", &[]),
        key("dataGeneralizations", "", &[]),
        key("datasetID", "", &[]),
        key("datasetName", "", &[]),
        key("dynamicProperties", "", &[]),
        key("informationWithheld", "", &[]),
        key("institutionCode", "", &[]),
        key("institutionID", "", &[]),
        key("ownerInstitutionCode", "", &[]),
    ],
    ..TableDef::new("DarwinCore Record")
};

pub static DARWIN_CORE_RESOURCE_RELATIONSHIP_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("relatedResourceID", "", &[]),
        key("relationshipAccordingTo", "", &[]),
        key("relationshipEstablishedDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("relationshipOfResource", "", &[]),
        key("relationshipOfResourceID", "", &[]),
        key("relationshipRemarks", "", &[]),
        key("resourceID", "", &[]),
        key("resourceRelationshipID", "", &[]),
    ],
    ..TableDef::new("DarwinCore ResourceRelationship")
};

pub static DARWIN_CORE_TAXON_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("acceptedNameUsage", "", &[]),
        key("acceptedNameUsageID", "", &[]),
        key("class", "", &[]),
        key("cultivarEpithet", "", &[]),
        key("family", "", &[]),
        key("genericName", "", &[]),
        key("genus", "", &[]),
        key("higherClassification", "", &[]),
        key("infragenericEpithet", "", &[]),
        key("infraspecificEpithet", "", &[]),
        key("kingdom", "", &[]),
        key("nameAccordingTo", "", &[]),
        key("nameAccordingToID", "", &[]),
        key("namePublishedIn", "", &[]),
        key("namePublishedInID", "", &[]),
        key("namePublishedInYear", "", &[]),
        key("nomenclaturalCode", "", &[]),
        key("nomenclaturalStatus", "", &[]),
        key("order", "", &[]),
        key("originalNameUsage", "", &[]),
        key("originalNameUsageID", "", &[]),
        key("parentNameUsage", "", &[]),
        key("parentNameUsageID", "", &[]),
        key("phylum", "", &[]),
        key("scientificName", "", &[]),
        key("scientificNameAuthorship", "", &[]),
        key("scientificNameID", "", &[]),
        key("specificEpithet", "", &[]),
        key("subFamily", "", &[]),
        key("subTribe", "", &[]),
        key("subgenus", "", &[]),
        key("superFamily", "", &[]),
        key("taxonConceptID", "", &[]),
        key("taxonID", "", &[]),
        key("taxonRank", "", &[]),
        key("taxonRemarks", "", &[]),
        key("taxonomicStatus", "", &[]),
        key("tribe", "", &[]),
        key("verbatimTaxonRank", "", &[]),
        key("vernacularName", "", &[Writable("lang-alt")]),
    ],
    ..TableDef::new("DarwinCore Taxon")
};

pub static DARWIN_CORE_DC_TERMS_LOCATION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("dwc"),
    tags: &[
        key("continent", "", &[]),
        key("coordinatePrecision", "", &[]),
        key("coordinateUncertaintyInMeters", "", &[]),
        key("country", "", &[]),
        key("countryCode", "", &[]),
        key("county", "", &[]),
        key("decimalLatitude", "", &[]),
        key("decimalLongitude", "", &[]),
        key("footprintSRS", "", &[]),
        key("footprintSpatialFit", "", &[]),
        key("footprintWKT", "", &[]),
        key("geodeticDatum", "", &[]),
        key("georeferenceProtocol", "", &[]),
        key("georeferenceRemarks", "", &[]),
        key("georeferenceSources", "", &[]),
        key("georeferenceVerificationStatus", "", &[]),
        key("georeferencedBy", "", &[]),
        key("georeferencedDate", "", &[]),
        key("higherGeography", "", &[]),
        key("higherGeographyID", "", &[]),
        key("island", "", &[]),
        key("islandGroup", "", &[]),
        key("locality", "", &[]),
        key("locationAccordingTo", "", &[]),
        key("locationID", "", &[]),
        key("locationRemarks", "", &[]),
        key("maximumDepthInMeters", "", &[]),
        key("maximumDistanceAboveSurfaceInMeters", "", &[]),
        key("maximumElevationInMeters", "", &[]),
        key("minimumDepthInMeters", "", &[]),
        key("minimumDistanceAboveSurfaceInMeters", "", &[]),
        key("minimumElevationInMeters", "", &[]),
        key("municipality", "", &[]),
        key("pointRadiusSpatialFit", "", &[]),
        key("stateProvince", "", &[]),
        key("verbatimCoordinateSystem", "", &[]),
        key("verbatimCoordinates", "", &[]),
        key("verbatimDepth", "", &[]),
        key("verbatimElevation", "", &[]),
        key("verbatimLatitude", "", &[]),
        key("verbatimLocality", "", &[]),
        key("verbatimLongitude", "", &[]),
        key("verbatimSRS", "", &[]),
        key("verticalDatum", "", &[]),
        key("waterBody", "", &[]),
    ],
    ..TableDef::new("DarwinCore DCTermsLocation")
};

/// Darwin Core tags.
pub static MAIN: TableDef = TableDef {
    groups: ["XMP", "XMP-dwc", "Other"],
    namespace: Namespace::Prefix("dwc"),
    writable: "string",
    tags: &[
        key("Event", "DCEvent", &[Struct(&EVENT), FlatName("Event")]),
        key("EventEventDate", "EventDate", &[Flat]),
        key("EventEventID", "EventID", &[Flat]),
        key("EventEventRemarks", "EventRemarks", &[Flat]),
        key("EventEventTime", "EventTime", &[Flat]),
        key("FossilSpecimen", "", &[Struct(&MATERIAL_SAMPLE)]),
        key("GeologicalContext", "", &[Struct(&DARWIN_CORE_GEOLOGICAL_CONTEXT_STRUCT), FlatName("")]),
        key("GeologicalContextBed", "GeologicalContextBed", &[Flat]),
        key("GeologicalContextFormation", "GeologicalContextFormation", &[Flat]),
        key("GeologicalContextGroup", "GeologicalContextGroup", &[Flat]),
        key("GeologicalContextMember", "GeologicalContextMember", &[Flat]),
        key("HumanObservation", "", &[Struct(&EVENT)]),
        key("Identification", "", &[Struct(&DARWIN_CORE_IDENTIFICATION_STRUCT), FlatName("")]),
        key("LivingSpecimen", "", &[Struct(&MATERIAL_SAMPLE)]),
        key("MachineObservation", "", &[Struct(&EVENT)]),
        key("MaterialSample", "", &[Struct(&MATERIAL_SAMPLE)]),
        key("MaterialSampleMaterialSampleID", "MaterialSampleID", &[Flat]),
        key("MeasurementOrFact", "", &[Struct(&DARWIN_CORE_MEASUREMENT_OR_FACT_STRUCT), FlatName("")]),
        key("Occurrence", "", &[Struct(&DARWIN_CORE_OCCURRENCE_STRUCT)]),
        key("OccurrenceOccurrenceDetails", "OccurrenceDetails", &[Flat]),
        key("OccurrenceOccurrenceID", "OccurrenceID", &[Flat]),
        key("OccurrenceOccurrenceRemarks", "OccurrenceRemarks", &[Flat]),
        key("OccurrenceOccurrenceStatus", "OccurrenceStatus", &[Flat]),
        key("Organism", "", &[Struct(&DARWIN_CORE_ORGANISM_STRUCT)]),
        key("OrganismOrganismID", "OrganismID", &[Flat]),
        key("OrganismOrganismName", "OrganismName", &[Flat]),
        key("OrganismOrganismRemarks", "OrganismRemarks", &[Flat]),
        key("OrganismOrganismScope", "OrganismScope", &[Flat]),
        key("PreservedSpecimen", "", &[Struct(&MATERIAL_SAMPLE)]),
        key("Record", "", &[Struct(&DARWIN_CORE_RECORD_STRUCT)]),
        key("ResourceRelationship", "", &[Struct(&DARWIN_CORE_RESOURCE_RELATIONSHIP_STRUCT), FlatName("")]),
        key("Taxon", "", &[Struct(&DARWIN_CORE_TAXON_STRUCT)]),
        key("TaxonTaxonConceptID", "TaxonConceptID", &[Flat]),
        key("TaxonTaxonID", "TaxonID", &[Flat]),
        key("TaxonTaxonRank", "TaxonRank", &[Flat]),
        key("TaxonTaxonRemarks", "TaxonRemarks", &[Flat]),
        key("dctermsLocation", "DCTermsLocation", &[
            Group2("Location"),
            Struct(&DARWIN_CORE_DC_TERMS_LOCATION_STRUCT),
            FlatName("DC"),
        ]),
    ],
    ..TableDef::new("DarwinCore::Main")
};

/// The date may be missing if there is a time.
fn event_date_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    let date = cx.inverse_date_with(v, None, true);
    cx.clear_warning();
    if date.truthy() {
        return date;
    }
    let date = cx.inverse_date_with(&cat!["2000:01:01 ", v], None, true);
    cx.clear_warning();
    if let (true, Some(time)) = (date.truthy(), re!(".* ").changed(&date, "")) {
        return time;
    }
    cx.set_warning("Invalid date/time or time-only value (use HH:MM:SS[.ss][+/-HH:MM|Z])");
    Undef
}
